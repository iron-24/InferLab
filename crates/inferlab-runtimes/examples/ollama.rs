use inferlab_core::{BenchmarkConfig, RunRequest, Runtime};
use inferlab_runtimes::Ollama;
use std::io::{self, Write};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = BenchmarkConfig::try_from(RunRequest {
        workload: Default::default(),
        mode: Runtime::Ollama,
        model: std::env::args()
            .nth(1)
            .unwrap_or_else(|| "qwen2.5:0.5b".into()),
        prompt: "Explain Rust ownership in one sentence.".into(),
        count: 1,
        limit: 64,
    })?;
    let client = Ollama::new()?;
    let model = client.prepare(&config, false, |_| {}).await?;
    println!("Using {}", model.model().name);
    let sample = client
        .generate(&model, config.prompt(), |s| {
            print!("{s}");
            let _ = io::stdout().flush();
        })
        .await?;
    println!(
        "\nFirst visible text {:.1} ms | Total {:.1} ms | {} output tokens",
        sample.first_ms,
        sample.latency_ms,
        sample.tokens.unwrap()
    );
    Ok(())
}
