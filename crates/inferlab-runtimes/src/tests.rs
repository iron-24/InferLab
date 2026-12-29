use super::*;
use inferlab_core::RunRequest;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

fn config() -> BenchmarkConfig {
    RunRequest {
        workload: Default::default(),
        mode: Runtime::Ollama,
        model: "test".into(),
        prompt: "Hi".into(),
        count: 1,
        limit: 32,
    }
    .try_into()
    .unwrap()
}
const TAGS: &str = r#"{"models":[{"name":"test:latest","digest":"abc"}]}"#;
const EMPTY: &str = r#"{"models":[]}"#;

async fn fake(replies: Vec<(&'static str, &'static str)>) -> Ollama {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Ollama::local(listener.local_addr().unwrap().port()).unwrap();
    tokio::spawn(async move {
        for (path, body) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                header.push(socket.read_u8().await.unwrap());
            }
            let header = String::from_utf8(header).unwrap().to_lowercase();
            assert_eq!(header.split_whitespace().nth(1).unwrap(), path);
            let size = header
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse()
                .unwrap();
            let mut data = vec![0; size];
            socket.read_exact(&mut data).await.unwrap();
            if size > 0 {
                let req: serde_json::Value = serde_json::from_slice(&data).unwrap();
                assert_eq!(req["model"], "test:latest");
                assert_eq!(req["stream"], true);
                if path == "/api/generate" {
                    assert_eq!(
                        req["options"],
                        json!({"num_predict":32,"temperature":0,"seed":42})
                    );
                }
            }
            let status = if body == "offline" {
                "503 Unavailable"
            } else {
                "200 OK"
            };
            let mut response = format!(
                "HTTP/1.1 {status}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            )
            .into_bytes();
            for b in body.bytes() {
                response.extend_from_slice(b"1\r\n");
                response.push(b);
                response.extend_from_slice(b"\r\n");
            }
            response.extend_from_slice(b"0\r\n\r\n");
            socket.write_all(&response).await.unwrap();
        }
    });
    client
}

#[tokio::test]
async fn pulls_then_streams() {
    let api = fake(vec![
        ("/api/tags", EMPTY),
        (
            "/api/pull",
            r#"{"status":"download","completed":1,"total":2}
{"status":"success"}
"#,
        ),
        ("/api/tags", TAGS),
        (
            "/api/generate",
            r#"{"thinking":"hidden","response":""}

{"response":"猫"}
{"response":"!","done":true,"eval_count":2,"prompt_eval_count":1,"done_reason":"stop"}"#,
        ),
    ])
    .await;
    let mut progress = Vec::new();
    let p = api
        .prepare(&config(), true, |e| progress.push(e))
        .await
        .unwrap();
    assert_eq!(progress.len(), 2);
    assert_eq!(progress[0].completed, Some(1));
    assert_eq!(progress[1].status, "success");
    assert_eq!(p.model().digest.as_deref(), Some("abc"));
    let mut pieces = Vec::new();
    let sample = api
        .generate(&p, "Hi", |s| pieces.push(s.to_owned()))
        .await
        .unwrap();
    assert_eq!(pieces, ["猫", "!"]);
    assert_eq!(sample.text, "猫!");
    assert_eq!(sample.tokens, Some(2));
    assert_eq!(sample.input_tokens, Some(1));
    assert_eq!(sample.reason.as_deref(), Some("stop"));
    assert!(sample.first_ms <= sample.latency_ms);
}
#[tokio::test]
async fn rejects_invalid_generation() {
    for (body, expected) in [
        ("offline", "503"),
        (r#"{"error":"boom"}"#, "boom"),
        ("bad", "invalid Ollama stream"),
        (r#"{"response":"partial"}"#, "incomplete"),
        (
            r#"{"response":"","done":true,"eval_count":1}"#,
            "no visible",
        ),
        (r#"{"response":"hi","done":true}"#, "token count"),
    ] {
        let api = fake(vec![("/api/tags", TAGS), ("/api/generate", body)]).await;
        let p = api.prepare(&config(), false, |_| {}).await.unwrap();
        let err = api
            .generate(&p, "Hi", |_| {})
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(expected), "{err}");
    }
}
#[tokio::test]
async fn enforces_local_only_and_pull_policy() {
    for (body, expected) in [
        (EMPTY, "not installed"),
        (
            r#"{"models":[{"name":"test:latest","remote_host":"remote"}]}"#,
            "local model",
        ),
    ] {
        let api = fake(vec![("/api/tags", body)]).await;
        assert!(
            api.prepare(&config(), false, |_| {})
                .await
                .unwrap_err()
                .to_string()
                .contains(expected)
        );
    }
}
#[tokio::test]
async fn rejects_failed_or_unfinished_pull() {
    for (body, expected) in [
        (r#"{"status":"downloading"}"#, "incomplete"),
        (r#"{"error":"pull failed"}"#, "pull failed"),
    ] {
        let api = fake(vec![("/api/tags", EMPTY), ("/api/pull", body)]).await;
        assert!(
            api.prepare(&config(), true, |_| {})
                .await
                .unwrap_err()
                .to_string()
                .contains(expected)
        );
    }
}

#[tokio::test]
async fn demo_persists_only_measured_rows() {
    let dir = tempfile::tempdir().unwrap();
    let c = RunRequest {
        workload: Default::default(),
        mode: Runtime::Demo,
        model: String::new(),
        prompt: "demo".into(),
        limit: 64,
        count: 5,
    }
    .try_into()
    .unwrap();
    let mut states = Vec::new();
    let run = benchmark(c, dir.path(), |state| states.push(state))
        .await
        .unwrap();
    assert_eq!(states[1], BenchmarkState::WarmingUp);
    assert_eq!(states.len(), 7);
    assert_eq!(run.rows.len(), 5);
    assert_eq!(run.summary.median_first, 94.);
    assert_eq!(run.rows[0].latency_ms, 814.);
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    let file = std::fs::File::open(dir.path().join(format!("{}.json", run.id))).unwrap();
    let saved: BenchmarkResult = serde_json::from_reader(file).unwrap();
    assert_eq!(saved.rows, run.rows);
    assert_eq!(saved.config, run.config);
}

#[tokio::test]
async fn incomplete_second_sample_leaves_history_empty() {
    let dir = tempfile::tempdir().unwrap();
    let c = RunRequest {
        workload: Default::default(),
        mode: Runtime::Ollama,
        model: "test".into(),
        prompt: "Hi".into(),
        limit: 32,
        count: 2,
    }
    .try_into()
    .unwrap();
    let good = r#"{"response":"ok","done":true,"eval_count":1}"#;
    let api = fake(vec![
        ("/api/tags", TAGS),
        ("/api/generate", good),
        ("/api/generate", good),
        ("/api/generate", r#"{"response":"incomplete"}"#),
    ])
    .await;
    let error = run_local(&api, c, dir.path(), |_| {}, |_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("incomplete"));
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}
#[tokio::test]
async fn excludes_greeting_and_repeats_workload() {
    let dir = tempfile::tempdir().unwrap();
    let calls = std::cell::RefCell::new(vec![]);
    let run = execute(
        RunRequest {
            workload: Default::default(),
            mode: Runtime::Ollama,
            model: "test".into(),
            prompt: "Hi".into(),
            count: 2,
            limit: 32,
        }
        .try_into()
        .unwrap(),
        None,
        dir.path(),
        async |prompt, i| {
            calls.borrow_mut().push((prompt.to_owned(), i));
            Ok::<_, Error>(demo(32, i.unwrap_or(1)))
        },
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(
        calls.into_inner(),
        vec![
            ("Write a short greeting.".into(), None),
            ("Hi".into(), Some(0)),
            ("Hi".into(), Some(1))
        ]
    );
    assert_eq!(run.rows, vec![demo(32, 0), demo(32, 1)]);
}

#[tokio::test]
async fn preview_excludes_warmup_and_preserves_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let api = fake(vec![
        ("/api/tags", TAGS),
        (
            "/api/generate",
            r#"{"response":"warmup","eval_count":1,"done":true}"#,
        ),
        (
            "/api/generate",
            r#"{"response":"Hello"}
{"response":" world","done":true,"eval_count":2}"#,
        ),
    ])
    .await;
    let mut chunks = vec![];
    let run = run_local(
        &api,
        config(),
        dir.path(),
        |_| {},
        |s| chunks.push(s.to_owned()),
    )
    .await
    .unwrap();
    assert_eq!(chunks, ["Hello", " world"]);
    assert_eq!(run.rows[0].text, chunks.concat());
}

fn concurrent() -> BenchmarkConfig {
    serde_json::from_value(serde_json::json!({"mode":"ollama","model":"test","prompt":"Hi","count":4,"limit":32,"concurrency":2,"cold":true,"unique_prompts":true})).unwrap()
}

#[tokio::test]
async fn bounds_overlap_orders_rows_and_uses_wall_time() {
    use std::cell::Cell;
    let active = Cell::new(0);
    let peak = Cell::new(0);
    let dir = tempfile::tempdir().unwrap();
    let run = execute(
        concurrent(),
        None,
        dir.path(),
        async |prompt, index| {
            let i = index.unwrap();
            assert_eq!(prompt, format!("[Request {}] Hi", i + 1));
            active.set(active.get() + 1);
            peak.set(peak.get().max(active.get()));
            tokio::time::sleep(std::time::Duration::from_millis(if i == 0 {
                20
            } else {
                5
            }))
            .await;
            active.set(active.get() - 1);
            let mut sample = demo(32, i);
            sample.load_ms = Some(1.);
            sample.prefill_ms = Some(10.);
            sample.decode_ms = Some(200.);
            sample.input_tokens = Some(5);
            Ok::<_, Error>(sample)
        },
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(peak.get(), 2);
    assert_eq!(run.schema_version, Some(2));
    for (i, row) in run.rows.iter().enumerate() {
        assert_eq!(row.first_ms, demo(32, i as u32).first_ms);
        assert_eq!(
            row.request_prompt.as_ref().unwrap(),
            &format!("[Request {}] Hi", i + 1)
        );
    }
    assert_eq!(run.decode_tps, Some(160.));
    assert_eq!(run.prefill_tps, Some(500.));
    assert_eq!(
        run.summary.throughput.unwrap(),
        128000. / run.wall_ms.unwrap()
    );
}

#[tokio::test]
async fn cancellation_and_partial_failure_never_save() {
    use std::cell::Cell;
    let dir = tempfile::tempdir().unwrap();
    let finished = Cell::new(0);
    for fail in [false, true] {
        let task = execute(
            concurrent(),
            None,
            dir.path(),
            async |_, index| {
                if index == Some(0) {
                    finished.set(finished.get() + 1);
                    return Ok(demo(32, 0));
                }
                if fail {
                    return Err(Error::Invalid("test failure"));
                }
                std::future::pending().await
            },
            |_| {},
        );
        let result = tokio::time::timeout(std::time::Duration::from_millis(20), task).await;
        if fail {
            assert!(result.unwrap().is_err())
        } else {
            assert!(result.is_err())
        }
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
    assert_eq!(finished.get(), 2);
}

#[tokio::test]
async fn converts_ollama_nanoseconds_and_preserves_sequential_rate() {
    let dir = tempfile::tempdir().unwrap();
    let event = r#"{"done":true,"response":"yes","eval_count":2,"prompt_eval_count":3,"load_duration":1200000,"prompt_eval_duration":3000000,"eval_duration":10000000}"#;
    let api = fake(vec![
        ("/api/tags", TAGS),
        ("/api/generate", event),
        ("/api/generate", event),
    ])
    .await;
    let run = run_local(&api, config(), dir.path(), |_| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(run.median_load_ms, Some(1.2));
    assert_eq!(run.median_prefill_ms, Some(3.));
    assert_eq!(run.median_decode_ms, Some(10.));
    assert_eq!(run.decode_tps, Some(200.));
    assert_eq!(run.prefill_tps, Some(1000.));
    assert_eq!(
        run.summary,
        inferlab_core::Summary::calculate(&run.rows).unwrap()
    );
}

#[test]
fn tag_rules_belong_to_ollama() {
    assert_eq!(local_tag("x").unwrap(), "x:latest");
    for id in ["x:", "x/y", "x:cloud", "-bad", "a:b:c"] {
        assert!(local_tag(id).is_err());
    }
}

#[tokio::test]
async fn discovery_lists_only_usable_local_models() {
    let api=fake(vec![("/api/tags",r#"{"models":[{"name":"local:latest"},{"name":"remote:latest","remote_host":"server"},{"name":"local:latest"}]}"#)]).await;
    let info = api.discover().await.unwrap();
    assert_eq!(info.models, ["local:latest"]);
    assert!(info.capabilities.contains(&"Streaming"));
}

#[tokio::test]
async fn external_adapter_preserves_namespaced_ids() {
    struct Other;
    impl InferenceRuntime for Other {
        type Session = ();
        async fn discover(&self) -> Result<Discovery> {
            Ok(Discovery {
                engine: "Test",
                endpoint: "offline".into(),
                models: vec!["org/model-v1".into()],
                capabilities: vec![],
            })
        }
        async fn open(
            &self,
            c: &BenchmarkConfig,
            _: Option<&mut dyn FnMut(PullProgress)>,
        ) -> Result<Session<()>> {
            assert_eq!(c.model(), self.discover().await?.models[0]);
            Ok(Session {
                model: c.model().into(),
                digest: None,
                state: (),
            })
        }
        async fn sample(
            &self,
            _: &(),
            _: &str,
            i: Option<u32>,
            _: &mut dyn FnMut(&str),
        ) -> Result<RequestSample> {
            Ok(demo(32, i.unwrap_or_default()))
        }
    }
    let c=serde_json::from_value(json!({"mode":"external","model":"org/model-v1","count":3,"limit":32,"prompt":"hi","concurrency":2})).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let run = run_adapter(&Other, c, dir.path(), |_| {}, |_| {}, None)
        .await
        .unwrap();
    assert_eq!(run.rows.len(), 3);
    assert_eq!(run.config.model(), "org/model-v1");
}
