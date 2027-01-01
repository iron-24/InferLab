use super::*;
use axum::body::to_bytes;
use tower::ServiceExt;

const DEMO: &str = r#"{"mode":"demo","prompt":"Synthetic","count":2,"limit":16}"#;

fn setup() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let app = App {
        connection: Connection::default(),
        dir: dir.path().join("runs"),
        slot: Arc::new(Semaphore::new(1)),
        sessions: Default::default(),
    };
    (dir, app)
}
fn post_run(body: &str) -> Request {
    Request::post("/run")
        .header(header::HOST, ADDRESS)
        .header(header::ORIGIN, "http://127.0.0.1:8765")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}
async fn text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn demo_progress_and_history() {
    let (_dir, app) = setup();
    let router = router(app.clone());
    let response = router.clone().oneshot(post_run(DEMO)).await.unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/x-ndjson; charset=utf-8"
    );
    let data = text(response).await;
    assert!(data.ends_with('\n'));
    let events: Vec<Value> = data
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(events.len(), 4);
    assert_eq!(events[0]["stage"], "Warming up");
    assert_eq!(events[1]["stage"], "Request 1 of 2");
    assert_eq!(events[2]["stage"], "Request 2 of 2");
    assert_eq!(events[3]["result"]["rows"].as_array().unwrap().len(), 2);
    fs::write(app.dir.join("broken.json"), "bad").unwrap();
    let req = Request::get("/history")
        .header(header::HOST, ADDRESS)
        .body(Body::empty())
        .unwrap();
    let history: Value =
        serde_json::from_str(&text(router.oneshot(req).await.unwrap()).await).unwrap();
    assert_eq!(history, json!([events[3]["result"]]));
}

#[tokio::test]
async fn rejects_foreign_origins_hosts_and_non_json() {
    let (_dir, app) = setup();
    for (key, value) in [
        (header::HOST, "other.example"),
        (header::ORIGIN, "https://other.example"),
        (header::CONTENT_TYPE, "text/plain"),
    ] {
        let mut req = post_run(DEMO);
        req.headers_mut().insert(key, value.parse().unwrap());
        assert_eq!(
            router(app.clone()).oneshot(req).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    assert!(!app.dir.exists());
}

#[tokio::test]
async fn rejects_oversize_and_invalid_inputs() {
    let (_dir, app) = setup();
    let router = router(app.clone());
    assert_eq!(
        router
            .clone()
            .oneshot(post_run(&" ".repeat(32769)))
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let error = text(router.oneshot(post_run("{}")).await.unwrap()).await;
    assert!(serde_json::from_str::<Value>(&error).unwrap()["error"].is_string());
    assert!(!app.dir.exists());
}

#[tokio::test]
async fn busy_slot_rejects_run_then_recovers() {
    let (_dir, app) = setup();
    let permit = app.slot.acquire().await.unwrap();
    let router = router(app.clone());
    let busy = text(router.clone().oneshot(post_run(DEMO)).await.unwrap()).await;
    assert!(busy.contains("Another benchmark is running"));
    assert!(!app.dir.exists());
    drop(permit);
    let ok = text(router.oneshot(post_run(DEMO)).await.unwrap()).await;
    assert!(ok.contains("\"result\""));
    assert_eq!(app.slot.available_permits(), 1);
}

#[test]
fn dashboard_targets_use_the_compatible_adapter_and_reject_inline_keys() {
    let (_dir, app) = setup();
    let mut headers = HeaderMap::new();
    let key = "x-inferlab-url";
    headers.insert(key, "http://localhost:8000".parse().unwrap());
    assert_ne!(
        target(&app, &headers).unwrap().mode(),
        app.connection.mode()
    );
    for url in [
        "file:///tmp",
        "https://user:pass@example.org",
        "https://example.org?key=test",
    ] {
        headers.insert(key, url.parse().unwrap());
        assert!(target(&app, &headers).is_err());
    }
}

fn connection_request(body: Value) -> Request {
    let mut request = post_run(&body.to_string());
    *request.uri_mut() = "/connect".parse().unwrap();
    request
        .headers_mut()
        .insert("x-inferlab-connect", "1".parse().unwrap());
    request
}

#[tokio::test]
async fn connections_require_origin_and_explicit_header() {
    let (_dir, app) = setup();
    for h in ["origin", "x-inferlab-connect"] {
        let mut request = connection_request(json!({"action":"disconnect"}));
        request.headers_mut().remove(h);
        assert_eq!(
            router(app.clone()).oneshot(request).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
}

#[tokio::test]
async fn protected_discovery_stream_and_revocation() {
    let (_dir, app) = setup();
    let api = Router::new()
        .route(
            "/v1/models",
            get(|headers: HeaderMap| async move {
                if headers
                    .get(header::AUTHORIZATION)
                    .is_none_or(|h| h != "Bearer synthetic-secret")
                {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                Json(json!({"data":[{"id":"org/chat","owned_by":"vllm"}]})).into_response()
            }),
        )
        .route(
            "/metrics",
            get(|headers: HeaderMap| async move {
                assert!(!headers.contains_key(header::AUTHORIZATION));
                "vllm:num_requests_running 0\n"
            }),
        )
        .route(
            "/v1/chat/completions",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer synthetic-secret");
                assert_eq!(body["model"], "org/chat");
                assert_eq!(body["max_tokens"], 16);
                assert!(body.get("stream_options").is_none());
                "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"}}]}\n\ndata: [DONE]\n\n"
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    let dashboard = router(app.clone());
    let discover =
        |key: &str| connection_request(json!({"action":"test","key":key,"url":url,"noUsage":true}));
    let failed = text(dashboard.clone().oneshot(discover("bad")).await.unwrap()).await;
    assert!(failed.contains("Authentication failed"));
    let data = text(
        dashboard
            .clone()
            .oneshot(discover("synthetic-secret"))
            .await
            .unwrap(),
    )
    .await;
    assert!(!data.contains("synthetic-secret"));
    let result: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(result["engine"], "vLLM");
    assert_eq!(result["metrics"], true);
    let id = result["session"].as_str().unwrap();
    assert!(
        app.sessions
            .get("https://elsewhere.invalid/v1", id)
            .is_err()
    );
    let mut request = connection_request(json!({"action":"stream","model":"org/chat"}));
    request
        .headers_mut()
        .insert("x-inferlab-url", url.parse().unwrap());
    request
        .headers_mut()
        .insert("x-inferlab-session", id.parse().unwrap());
    let stream = text(dashboard.clone().oneshot(request).await.unwrap()).await;
    assert_eq!(
        serde_json::from_str::<Value>(&stream).unwrap(),
        json!({"stream":true,"usage":false})
    );
    assert!(!app.dir.exists());
    let forget = connection_request(json!({"action":"disconnect","session":id}));
    dashboard.oneshot(forget).await.unwrap();
    assert!(app.sessions.get(&url, id).is_err());
    task.abort();
}
