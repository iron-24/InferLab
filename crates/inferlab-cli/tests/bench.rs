use serde_json::Value;
use std::{fs, process::Command};

fn cli(dir: &tempfile::TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_inferlab"));
    cmd.current_dir(dir.path()).arg("bench");
    cmd
}

#[test]
fn preview_is_optional_and_separate_from_json() {
    let dir = tempfile::tempdir().unwrap();
    for verbose in [false, true] {
        let mut cmd = cli(&dir);
        cmd.args([
            "--runtime",
            "demo",
            "--requests",
            "2",
            "--max-tokens",
            "12",
            "--prompt",
            "synthetic",
        ]);
        if verbose {
            cmd.arg("--verbose");
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success());
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["rows"].as_array().unwrap().len(), 2);
        assert_eq!(json["config"]["prompt"], "synthetic");
        assert_eq!(json["rows"][0]["tokens"], 12);
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(
            err.matches("Simulated output").count(),
            if verbose { 2 } else { 0 }
        );
        assert!(err.contains("Request 2/2"));
        let path = dir
            .path()
            .join("runs")
            .join(format!("{}.json", json["id"].as_str().unwrap()));
        assert_eq!(
            json,
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap()
        );
    }
}
#[test]
fn invalid_arguments_write_no_results() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        ["--runtime", "bad"],
        ["--requests", "0"],
        ["--max-tokens", "513"],
        ["--model", "cloud"],
        ["--bogus", "1"],
        ["--prompt", " "],
    ] {
        let out = cli(&dir).args(args).output().unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
    assert!(!dir.path().join("runs").exists());
}
