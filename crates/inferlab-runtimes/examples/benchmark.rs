use inferlab_core::{BenchmarkConfig, BenchmarkState, RunRequest, Runtime, benchmark::RunError};
use std::path::Path;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), RunError> {
    let model = std::env::args().nth(1).unwrap_or_else(|| "demo".into());
    let mode = if model == "demo" {
        Runtime::Demo
    } else {
        Runtime::Ollama
    };
    let config = BenchmarkConfig::try_from(RunRequest {
        workload: Default::default(),
        mode,
        model,
        prompt: "Explain how a GPU speeds up matrix multiplication in three sentences.".into(),
        count: 5,
        limit: 64,
    })?;
    println!(
        "{} | {} requests | {} token cap",
        config.model(),
        config.count(),
        config.limit()
    );
    let run = inferlab_runtimes::benchmark(config, Path::new("runs"), |state| match state {
        BenchmarkState::WarmingUp => eprintln!("Warm-up (excluded)"),
        BenchmarkState::Running { completed, total } => {
            eprintln!("Request {} of {total}", completed + 1)
        }
        _ => {}
    })
    .await?;
    let s = run.summary;
    println!(
        "Median first text: {:.1} ms\nMedian latency: {:.1} ms\nP95 latency: {:.1} ms\nThroughput: {:.2} output tok/s\nSaved runs/{}.json",
        s.median_first,
        s.median_latency,
        s.p95_latency,
        s.throughput.unwrap(),
        run.id
    );
    Ok(())
}
