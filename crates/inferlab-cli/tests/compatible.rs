//! Exercise the real CLI against a loopback vLLM-style HTTP fixture.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    thread,
};

fn fixture(replies: Vec<(&'static str, String)>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut requests = vec![];
        for (status, body) in replies {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0)
            }
            let size = headers
                .to_lowercase()
                .lines()
                .find_map(|h| h.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse()
                .unwrap();
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes).unwrap();
            requests.push(headers + &String::from_utf8(bytes).unwrap());
            let mime = if body.starts_with('{') {
                "application/json"
            } else {
                "text/event-stream"
            };
            write!(socket,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").unwrap();
            let mut stream = Vec::new();
            for b in body.bytes() {
                stream.extend_from_slice(&[b'1', 13, 10, b, 13, 10]);
            }
            stream.extend_from_slice(b"0\r\n\r\n");
            socket.write_all(&stream).unwrap();
        }
        requests
    });
    (url, handle)
}

const LIST: &str = r#"{"data":[{"id":"org/chat-1"}]}"#;
const TEXT: &str = ": heartbeat\r\n\r\ndata: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"猫\"},\"finish_reason\":\"stop\"}]}\n\n";
fn command(dir: &tempfile::TempDir, url: &str, sub: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_inferlab"));
    cmd.current_dir(dir.path())
        .env("TEST_TOKEN", "private-fixture-key")
        .args([sub, "--url", url, "--api-key-env", "TEST_TOKEN", "--json"]);
    cmd
}

#[test]
fn discovers_model_handles_split_utf8_and_late_usage() {
    let dir = tempfile::tempdir().unwrap();
    let body = format!(
        "{TEXT}data: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[],"usage":{"prompt_tokens":8,"completion_tokens":2}})
    );
    let (url, server) = fixture(vec![
        ("401 Unauthorized", "private-fixture-key".into()),
        ("200 OK", LIST.into()),
        ("200 OK", body),
    ]);
    let failed = command(&dir, &url, "check")
        .env("TEST_TOKEN", "incorrect")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let err = String::from_utf8(failed.stderr).unwrap();
    assert!(err.contains("Authentication failed") && !err.contains("private-fixture-key"));
    let output = command(&dir, &url, "bench")
        .args(["--requests", "1", "--cold", "--verbose"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let requests = server.join().unwrap();
    assert!(requests[0].contains("Bearer incorrect"));
    assert!(requests[1].starts_with("GET /v1/models "));
    assert!(requests[2].starts_with("POST /v1/chat/completions "));
    assert!(requests[2].contains("Bearer private-fixture-key"));
    let body: Value = serde_json::from_str(requests[2].split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(body["model"], "org/chat-1");
    assert_eq!(body["stream_options"]["include_usage"], true);
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(!json.contains("private-fixture-key"));
    let result: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(result["rows"][0]["text"], "猫");
    assert_eq!(result["rows"][0]["tokens"], 2);
    assert_eq!(result["rows"][0]["input_tokens"], 8);
    assert!(result["throughput"].is_number());
}

#[test]
fn missing_usage_preserves_latency_and_interrupted_stream_fails() {
    let dir = tempfile::tempdir().unwrap();
    let (url, server) = fixture(vec![
        ("200 OK", TEXT.into()),
        ("200 OK", format!("{TEXT}data: [DONE]\n\n")),
    ]);
    let run = || {
        command(&dir, &format!("{url}/v1/"), "bench")
            .args([
                "--cold",
                "--model",
                "org/chat-1",
                "--requests",
                "1",
                "--no-usage",
            ])
            .output()
            .unwrap()
    };
    assert!(!run().status.success());
    assert!(!dir.path().join("runs").exists());
    let result: Value = serde_json::from_slice(&run().stdout).unwrap();
    assert!(result["median_first"].is_number());
    assert!(result["rows"][0]["tokens"].is_null());
    assert!(result["throughput"].is_null());
    assert!(!server.join().unwrap()[1].contains("stream_options"));
}

#[test]
fn profile_does_not_forward_credentials_or_require_metrics() {
    let dir = tempfile::tempdir().unwrap();
    let (url, server) = fixture(vec![
        ("403 Forbidden", "protected".into()),
        ("200 OK", format!("{TEXT}data: [DONE]\n\n")),
    ]);
    let out = command(&dir, &url, "bench")
        .args(["--profile", "--model", "test", "--cold", "--requests", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("GET /metrics "));
    assert!(!requests[0].to_lowercase().contains("authorization"));
    assert!(requests[1].contains("Bearer private-fixture-key"));
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(!json.contains("private-fixture-key"));
    let data: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(data["profile"]["requests"][0]["request"], 1);
    assert!(
        data["profile"]["notes"]
            .to_string()
            .contains("No vLLM counters")
    );
    assert!(data["profile"]["tokens_per_client_gpu_joule"].is_null());
}

#[test]
fn profile_samples_queue_and_prefix_counters() {
    let dir = tempfile::tempdir().unwrap();
    let (url,server)=fixture(vec![
        ("200 OK","vllm:num_requests_waiting 1\nvllm:prefix_cache_hits_total 100\nvllm:prefix_cache_queries_total 200\n".into()),
        ("200 OK",format!("{TEXT}data: [DONE]\n\n")),
        ("200 OK","vllm:num_requests_waiting 0\nvllm:prefix_cache_hits_total 104\nvllm:prefix_cache_queries_total 205\n".into()),
    ]);
    let out = command(&dir, &url, "bench")
        .args(["--profile", "--model", "test", "--cold", "--requests", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    let requests = server.join().unwrap();
    assert!(requests[2].starts_with("GET /metrics "));
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["profile"]["prefix_hit_pct"], 80.);
    assert_eq!(data["profile"]["metrics"]["server_waiting"]["peak"], 1.);
    assert!(
        data["profile"]["notes"]
            .to_string()
            .contains("waiting requests")
    );
}
