//! Browser-selected API clients. The browser gets an opaque, short-lived handle.
use super::*;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::time::timeout;

struct Session {
    address: String,
    client: Connection,
    last_used: Instant,
}
#[derive(Default, Clone)]
pub(super) struct Sessions(Arc<Mutex<HashMap<String, Session>>>);
impl Sessions {
    fn put(&self, address: &str, client: Connection) -> String {
        let mut sessions = self.0.lock().unwrap();
        if sessions.len() >= 64
            && let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, s)| s.last_used)
                .map(|(id, _)| id.clone())
        {
            sessions.remove(&oldest);
        }
        let id = uuid::Uuid::new_v4().to_string();
        sessions.insert(
            id.clone(),
            Session {
                address: address.into(),
                client,
                last_used: Instant::now(),
            },
        );
        id
    }
    pub(super) fn get(&self, address: &str, id: &str) -> Result<Connection, String> {
        let mut sessions = self.0.lock().unwrap();
        sessions.retain(|_, v| v.last_used.elapsed() < Duration::from_secs(12 * 3600));
        let entry = sessions
            .get_mut(id)
            .filter(|s| s.address == address)
            .ok_or("Connection expired. Reconnect to this server.")?;
        entry.last_used = Instant::now();
        Ok(entry.client.clone())
    }
    fn remove(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }
}

enum Secret {
    Read,
    Write(String),
    Delete,
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
async fn vault(url: &str, action: Secret) -> Result<Option<String>, String> {
    let url = url.to_owned();
    tokio::task::spawn_blocking(move || {
        let entry = keyring::Entry::new("InferLab", &url)
            .map_err(|_| "Credential store unavailable. Use a session key.")?;
        credential(&entry, action)
    })
    .await
    .map_err(|_| "Credential store unavailable.")?
    .map_err(str::to_owned)
}
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn credential(entry: &keyring::Entry, action: Secret) -> Result<Option<String>, &'static str> {
    match action {
        Secret::Read => entry.get_password().map(Some).map_err(
            |_| "Cannot unlock saved key. Enter it again or check the system credential store.",
        ),
        Secret::Write(key) => entry
            .set_password(&key)
            .map(|_| None)
            .map_err(|_| "Key could not be saved. This session still works."),
        Secret::Delete => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Cannot remove key. Unlock the system credential store and retry."),
        },
    }
}

#[cfg(all(
    test,
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
#[test]
fn saved_key_lifecycle() {
    let entry =
        keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default());
    assert!(credential(&entry, Secret::Read).is_err());
    credential(&entry, Secret::Write("test-key".into())).unwrap();
    assert_eq!(
        credential(&entry, Secret::Read).unwrap().as_deref(),
        Some("test-key")
    );
    credential(&entry, Secret::Delete).unwrap();
    assert!(credential(&entry, Secret::Read).is_err());
    credential(&entry, Secret::Delete).unwrap();
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
async fn vault(_: &str, _: Secret) -> Result<Option<String>, String> {
    Err("Use a session key on this platform.".into())
}

pub(super) async fn action(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    // Same-origin browser POST only. CLI credentials never leave the CLI client.
    if !headers.contains_key(header::ORIGIN)
        || headers.get("x-inferlab-connect").is_none_or(|v| v != "1")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    Json(
        handle(app, headers, body)
            .await
            .unwrap_or_else(|error| json!({"error":error})),
    )
    .into_response()
}

async fn handle(app: App, headers: HeaderMap, body: Value) -> Result<Value, String> {
    let string = |name: &str| body[name].as_str().unwrap_or_default();
    let url = string("url");
    match string("action") {
        "disconnect" => {
            app.sessions.remove(string("session"));
            if body["deleteKey"] == true {
                vault(url, Secret::Delete).await?;
            }
            return Ok(json!({"ok":true}));
        }
        "stream" => {
            let client = target(&app, &headers)?;
            let model = string("model").to_owned();
            let permit = app
                .slot
                .clone()
                .try_acquire_owned()
                .map_err(|_| "Finish the current benchmark first.")?;
            let runtime = tokio::runtime::Handle::current();
            let probe = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                runtime.block_on(timeout(Duration::from_secs(45), client.probe(model)))
            });
            let result = probe.await.map_err(|_| "Streaming test interrupted.")?
                .map_err(|_| "No response within 45 seconds. Check the server or wait for the model to load.")?
                .map_err(|e| e.to_string())?;
            return Ok(json!({"stream":true,"usage":result}));
        }
        "test" => {}
        _ => return Err("Unknown connection action".into()),
    }
    let mut key = string("key").trim().to_owned();
    if body["unlock"] == true && key.is_empty() {
        key = vault(url, Secret::Read)
            .await?
            .ok_or("Saved key unavailable")?;
    }
    let client = Connection::compatible(
        url,
        (!key.is_empty()).then(|| key.clone()),
        180,
        body["noUsage"] != true,
    )
    .map_err(|e| e.to_string())?;
    let mut info = timeout(Duration::from_secs(8), client.check(client.mode()))
        .await
        .map_err(|_| "Connection timed out. Check the address, port or VPN.")?
        .map_err(|e| e.to_string())?;
    let metrics = inferlab_telemetry::has_vllm_metrics(&info.endpoint).await;
    if metrics {
        info.engine = "vLLM";
    }
    let mut reply = json!(info);
    reply["mode"] = json!("external");
    reply["metrics"] = json!(metrics);
    if !key.is_empty() {
        if body["persist"] == true {
            match vault(url, Secret::Write(key)).await {
                Ok(_) => reply["stored"] = json!(true),
                Err(note) => reply["warning"] = json!(note),
            }
        }
        reply["session"] = json!(app.sessions.put(url, client));
    }
    Ok(reply)
}
