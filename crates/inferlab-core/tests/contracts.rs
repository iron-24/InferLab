use inferlab_core::{BenchmarkConfig, BenchmarkResult};
use serde_json::{Value, from_value, json, to_value};
fn config() -> Value {
    json!({"mode":"ollama","model":"test","prompt":"Hello","count":1,"limit":8})
}
#[test]
fn validates_before_execution() {
    for (key, value) in [
        ("count", json!(0)),
        ("count", json!(51)),
        ("limit", json!(7)),
        ("limit", json!(513)),
        ("prompt", json!("  ")),
        ("prompt", json!("a".repeat(4001))),
        ("mode", json!("unknown")),
        ("model", json!("x/y")),
        ("model", json!("x:cloud")),
        ("model", json!("x:")),
    ] {
        let mut c = config();
        c[key] = value;
        assert!(from_value::<BenchmarkConfig>(c.clone()).is_err(), "{c}");
    }
}
#[test]
fn normalizes_local_tags_and_accepts_upper_bounds() {
    let mut c = config();
    c["count"] = json!(50);
    c["limit"] = json!(512);
    c["prompt"] = json!("猫".repeat(4000));
    assert_eq!(
        from_value::<BenchmarkConfig>(c).unwrap().model(),
        "test:latest"
    );
}
#[test]
fn python_history_round_trip() {
    for demo in [true, false] {
        let mut c = config();
        let mut row = json!({"first_ms":10.0,"latency_ms":100.0,"tokens":2,"text":"Hi"});
        if demo {
            c["mode"] = json!("demo");
            c["model"] = json!("Simulator");
        } else {
            c["model"] = json!("test:latest");
            row["reason"] = json!("stop");
            row["input_tokens"] = json!(3);
        }
        let run = json!({"config":c,"date":"2026-01-01T00:00:00+00:00","id":"example","host":"test","digest":if demo {None}else{Some("abc")},"rows":[row],"median_first":10.0,"median_latency":100.0,"p95_latency":100.0,"throughput":20.0});
        let parsed: BenchmarkResult = from_value(run.clone()).unwrap();
        assert_eq!(to_value(parsed).unwrap(), run);
    }
}
