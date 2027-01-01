use serde_json::{Value, json};
use std::{fs, process::Command};

fn sample(ms: f64) -> Value {
    json!({"id":"fixture","date":"2026-01-01","host":"test","schema_version":2,
        "config":{"mode":"demo","model":"Simulator","prompt":"private example","count":1,"limit":16},
        "median_latency":ms,"p95_latency":ms,"median_first":5.0,"throughput":10000./ms,
        "rows":[{"first_ms":5.0,"latency_ms":ms,"tokens":10,"text":"private output"}]})
}
fn check(candidate: Value, args: &[&str], code: i32) -> Value {
    let dir = tempfile::tempdir().unwrap();
    for (file, data) in [("before.json", sample(100.)), ("after.json", candidate)] {
        fs::write(dir.path().join(file), data.to_string()).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_inferlab"))
        .current_dir(dir.path())
        .args(["regress", "before.json", "after.json", "--json"])
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(code), "{text}");
    assert!(!text.contains("private"));
    serde_json::from_str(&text).unwrap()
}

#[test]
fn ci_passes_on_threshold_and_fails_beyond_it() {
    assert_eq!(check(sample(110.), &[], 0)["status"], "pass");
    assert_eq!(check(sample(111.), &[], 1)["status"], "fail");
    assert_eq!(
        check(sample(111.), &["--max-latency-pct", "15"], 1)["checks"][1]["passed"],
        false
    );
    assert_eq!(
        check(sample(108.), &["--max-throughput-drop-pct", "5"], 1)["checks"][2]["passed"],
        false
    );
    assert_eq!(
        check(sample(80.), &["--max-throughput-drop-pct", "0"], 0)["status"],
        "pass"
    );
}
#[test]
fn ci_rejects_mismatches_missing_measurements_and_bad_limits() {
    let mut other = sample(100.);
    other["config"]["prompt"] = json!("different");
    check(other, &[], 2);
    let mut partial = sample(100.);
    partial["rows"] = json!([]);
    check(partial, &[], 2);
    let mut missing = sample(100.);
    missing["throughput"] = Value::Null;
    check(missing, &["--max-throughput-drop-pct", "5"], 2);
    check(sample(100.), &["--max-p95-pct", "NaN"], 2);
    check(json!({"schema":1,"runs":[]}), &[], 2);
}
