//! Loopback-only HTTP dashboard.
mod connections;
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};

use inferlab_core::{BenchmarkConfig, BenchmarkResult, BenchmarkState};
use inferlab_runtimes::{Connection, PullProgress};
use serde_json::{Value, json};
use std::{
    convert::Infallible,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{Semaphore, mpsc};
use tokio_stream::wrappers::ReceiverStream;

const ADDRESS: &str = "127.0.0.1:8765";
const HTML: &str = include_str!("../../../index.html");

#[derive(Clone)]
struct App {
    connection: Connection,
    dir: PathBuf,
    slot: Arc<Semaphore>,
    sessions: connections::Sessions,
}

pub async fn serve(connection: Connection) -> io::Result<()> {
    let listener = tokio::net::TcpListener::bind(ADDRESS).await?;
    eprintln!("Open http://{ADDRESS} in your browser. Press Ctrl+C to stop.");
    axum::serve(
        listener,
        router(App {
            connection,
            dir: "runs".into(),
            slot: Arc::new(Semaphore::new(1)),
            sessions: Default::default(),
        }),
    )
    .await
}

fn router(app: App) -> Router {
    Router::new()
        .route("/", get(async || Html(HTML)))
        .route(
            "/experiments.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../experiments.js"),
                )
            }),
        )
        .route(
            "/sweeps.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../sweeps.js"),
                )
            }),
        )
        .route(
            "/profile.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../profile.js"),
                )
            }),
        )
        .route(
            "/reports.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../reports.js"),
                )
            }),
        )
        .route(
            "/connections.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../connections.js"),
                )
            }),
        )
        .route("/connect", post(connections::action))
        .route("/history", get(history))
        .route("/connection", get(connection_info))
        .route("/models", get(models))
        .route("/run", post(run))
        .layer(DefaultBodyLimit::max(32768))
        .layer(middleware::from_fn(local_only))
        .with_state(app)
}

async fn local_only(req: Request, next: Next) -> Response {
    let headers = req.headers();
    if headers.get(header::HOST).is_none_or(|h| h != ADDRESS)
        || headers
            .get_all(header::ORIGIN)
            .iter()
            .any(|h| h != "http://127.0.0.1:8765")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
        .headers_mut()
        .insert(header::X_FRAME_OPTIONS, "DENY".parse().unwrap());
    response
}

// Browser sessions are bound to a single API base URL.
// Credentials supplied at launch are scoped to the original CLI connection.
fn target(app: &App, headers: &HeaderMap) -> Result<Connection, String> {
    let Some(header) = headers.get("x-inferlab-url") else {
        return Ok(app.connection.clone());
    };
    let url = header.to_str().map_err(|_| "Invalid API base URL")?;
    if let Some(id) = headers.get("x-inferlab-session") {
        return app
            .sessions
            .get(url, id.to_str().map_err(|_| "Invalid session")?);
    }
    Connection::compatible(url, None, 180, !headers.contains_key("x-inferlab-no-usage"))
        .map_err(|e| e.to_string())
}

async fn connection_info(State(app): State<App>, headers: HeaderMap) -> Json<Value> {
    let connection = match target(&app, &headers) {
        Ok(c) => c,
        Err(error) => return Json(json!({"error":error,"mode":"external"})),
    };
    let mode = connection.mode();
    let result =
        tokio::time::timeout(std::time::Duration::from_secs(6), connection.check(mode)).await;
    Json(match result {
        Ok(Ok(info)) => {
            let mut value = json!(info);
            value["mode"] = json!(mode);
            value
        }
        Ok(Err(e)) => json!({"error":e.to_string(),"mode":mode}),
        Err(_) => {
            json!({"error":"Connection timed out. Check the server and refresh.","mode":mode})
        }
    })
}
async fn models(state: State<App>, headers: HeaderMap) -> Json<Value> {
    let Json(info) = connection_info(state, headers).await;
    Json(info.get("models").cloned().unwrap_or(info))
}

fn recent(dir: &Path) -> io::Result<Vec<BenchmarkResult>> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            if p.extension()? != "json" || !entry.file_type().ok()?.is_file() {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok()?, p))
        })
        .collect();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    Ok(paths
        .into_iter()
        .filter_map(|(_, p)| {
            let run: BenchmarkResult = serde_json::from_slice(&fs::read(p).ok()?).ok()?;
            (!run.rows.is_empty()).then_some(run)
        })
        .take(30)
        .collect())
}

async fn history(State(app): State<App>) -> Result<Json<Vec<BenchmarkResult>>, StatusCode> {
    tokio::task::spawn_blocking(move || recent(&app.dir))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn line(event: Value) -> Bytes {
    Bytes::from(format!("{event}\n"))
}

async fn run(State(app): State<App>, headers: axum::http::HeaderMap, body: Bytes) -> Response {
    if headers
        .get(header::CONTENT_TYPE)
        .is_none_or(|h| h != "application/json")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let allow_pull = !headers.contains_key("x-inferlab-comparison");
    let mime = [(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")];
    let connection = match target(&app, &headers) {
        Ok(c) => c,
        Err(error) => return (mime, line(json!({"error":error}))).into_response(),
    };
    let config = match serde_json::from_slice::<BenchmarkConfig>(&body) {
        Ok(c) => c,
        Err(e) => return (mime, line(json!({"error":e.to_string()}))).into_response(),
    };
    let Ok(permit) = app.slot.try_acquire_owned() else {
        return (mime, line(json!({"error":"Another benchmark is running."}))).into_response();
    };
    let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(64);
    // Keep the engine's synchronous history writes off the HTTP event loop.
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        handle.block_on(async move {
            let stage = |s: String| {
                let _ = tx.try_send(Ok(line(json!({"stage":s}))));
            };
            let mut last_pull = None;
            let mut pull = |p: PullProgress| {
                let status = match p.total {
                    Some(t) if t > 0 => format!(
                        "{} {}%",
                        p.status,
                        p.completed.unwrap_or_default().saturating_mul(100) / t
                    ),
                    _ => p.status,
                };
                if last_pull.as_ref() != Some(&status) {
                    stage(status.clone());
                    last_pull = Some(status);
                }
            };
            let task = connection.run(
                config,
                &app.dir,
                |state| match state {
                    BenchmarkState::WarmingUp => stage("Warming up".into()),
                    BenchmarkState::Running { completed, total } => {
                        stage(format!("Request {} of {total}", completed + 1))
                    }
                    _ => {}
                },
                |_| {},
                if allow_pull { Some(&mut pull) } else { None },
            );
            // Closing the response stream cancels all in-flight generation.
            let result = tokio::select! {biased; _=tx.closed()=>return, result=task=>result};
            drop(permit);
            let event = match result {
                Ok(r) => json!({"result":r}),
                Err(e) => json!({"error":e.to_string()}),
            };
            let _ = tx.send(Ok(line(event))).await;
        })
    });
    (mime, Body::from_stream(ReceiverStream::new(rx))).into_response()
}

#[cfg(test)]
mod tests;
