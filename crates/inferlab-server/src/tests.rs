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
