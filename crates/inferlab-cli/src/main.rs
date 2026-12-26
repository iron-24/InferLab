use clap::{Parser, Subcommand, ValueEnum};
use inferlab_core::{BenchmarkState, RunRequest, Runtime, benchmark::RunError};
use std::{
    io::{self, IsTerminal, Write},
    path::Path,
    process::ExitCode,
    sync::mpsc,
    thread,
};

#[derive(Parser)]
#[command(name = "inferlab", version, about = "Benchmark local inference")]
struct Cli {
    /// Local Ollama port. Also works with a local tunnel.
    #[arg(long,global=true,default_value_t=11434,value_parser=clap::value_parser!(u16).range(1..))]
    ollama_port: u16,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check connectivity and list models and supported features without generating.
    Check {
        #[arg(long, value_enum, default_value = "ollama")]
        runtime: Backend,
        #[arg(long)]
        json: bool,
    },
    /// Benchmark a local model with bounded concurrency.
    Bench(Bench),
    /// Serve the local dashboard at http://127.0.0.1:8765.
    Serve,
}
#[derive(Clone, Copy, ValueEnum)]
enum Backend {
    Ollama,
    Demo,
}

#[derive(clap::Args)]
struct Bench {
    /// Demo uses synthetic measurements without Ollama.
    #[arg(long, value_enum, default_value = "ollama")]
    runtime: Backend,
    /// Installed local Ollama tag. No automatic downloads.
    #[arg(long, default_value = "qwen2.5:0.5b")]
    model: String,
    /// Workload repeated for each measured request.
    #[arg(
        long,
        default_value = "Explain how a GPU speeds up matrix multiplication in three sentences."
    )]
    prompt: String,
    /// Number of measured requests (1-50).
    #[arg(long, default_value_t = 5)]
    requests: u32,
    /// Maximum generated tokens per request (8-512).
    #[arg(long, default_value_t = 64)]
    max_tokens: u32,
    /// Maximum in-flight requests, up to the request count.
    #[arg(long, default_value_t = 1)]
    concurrency: u32,
    /// Skip warm-up. Does not evict loaded weights.
    #[arg(long)]
    cold: bool,
    /// Prefix each measured prompt with its request number.
    #[arg(long)]
    unique_prompts: bool,
    /// Preview text on stderr (first request only with concurrency > 1).
    #[arg(short, long)]
    verbose: bool,
    /// Print the full JSON record even on a terminal (automatic when piped).
    #[arg(long)]
    json: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let connection = inferlab_runtimes::Connection::local(cli.ollama_port).expect("validated port");
    let result = match cli.command {
        Command::Check { runtime, json } => check(connection, runtime, json).await,
        Command::Bench(args) => run(args, connection).await,
        Command::Serve => inferlab_server::serve(connection).await.map_err(Into::into),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("inferlab: {e}");
            ExitCode::FAILURE
        }
    }
}

enum DisplayEvent {
    Progress(BenchmarkState),
    Chunk(String),
}

// Keep slow terminal writes off the inference task. Only preview chunks
// may be dropped under backpressure; the saved response is always complete.
fn display(rx: mpsc::Receiver<DisplayEvent>) {
    let mut err = io::stderr().lock();
    let mut streaming = false;
    for event in rx {
        match event {
            DisplayEvent::Progress(state) => {
                if streaming {
                    let _ = writeln!(err);
                    streaming = false;
                }
                match state {
                    BenchmarkState::WarmingUp => {
                        let _ = writeln!(err, "Warm-up (excluded)");
                    }
                    BenchmarkState::Running { completed, total } => {
                        let _ = writeln!(err, "Request {}/{total}", completed + 1);
                    }
                    _ => {}
                }
            }
            DisplayEvent::Chunk(chunk) => {
                if !streaming {
                    let _ = write!(err, "  │ ");
                    streaming = true;
                }
                for ch in chunk.chars() {
                    match ch {
                        '\n' => {
                            let _ = write!(err, "\n  │ ");
                        }
                        c if !c.is_control() => {
                            let _ = write!(err, "{c}");
                        }
                        _ => {}
                    }
                }
                let _ = err.flush();
            }
        }
    }
    if streaming {
        let _ = writeln!(err);
    }
}

async fn check(
    connection: inferlab_runtimes::Connection,
    backend: Backend,
    json: bool,
) -> Result<(), RunError> {
    let info = connection
        .check(match backend {
            Backend::Ollama => Runtime::Ollama,
            Backend::Demo => Runtime::Demo,
        })
        .await?;
    if json {
        println!("{}", serde_json::to_string(&info)?);
        return Ok(());
    }
    println!(
        "{} ready · {}\n{}",
        info.engine,
        info.endpoint,
        info.capabilities.join(" · ")
    );
    if info.models.is_empty() {
        println!(
            "No local models. Install one with ollama pull qwen2.5:0.5b or try inferlab bench --runtime demo"
        );
    } else {
        println!("Available models");
        for model in info.models {
            println!("  {model}");
        }
    }
    Ok(())
}

async fn run(args: Bench, connection: inferlab_runtimes::Connection) -> Result<(), RunError> {
    let config = RunRequest {
        workload: inferlab_core::Workload {
            concurrency: args.concurrency,
            cold: args.cold,
            unique_prompts: args.unique_prompts,
        },
        mode: match args.runtime {
            Backend::Demo => Runtime::Demo,
            Backend::Ollama => Runtime::Ollama,
        },
        model: args.model,
        prompt: args.prompt,
        count: args.requests,
        limit: args.max_tokens,
    }
    .try_into()?;
    let (tx, rx) = mpsc::sync_channel(256);
    let mut skipped = false;
    if args.verbose && args.concurrency > 1 {
        eprintln!("Concurrent preview: request 1 only");
    }
    let writer = thread::spawn(move || display(rx));
    let result = {
        let task = connection.run(
            config,
            Path::new("runs"),
            |state| {
                if args.verbose
                    && args.concurrency > 1
                    && matches!(state, BenchmarkState::Running { completed: 1.., .. })
                {
                    return;
                }
                let _ = tx.send(DisplayEvent::Progress(state));
            },
            |chunk| {
                if args.verbose && tx.try_send(DisplayEvent::Chunk(chunk.to_owned())).is_err() {
                    skipped = true;
                }
            },
            None,
        );
        tokio::select! {
            biased;
            signal = tokio::signal::ctrl_c() => {
                signal?;
                Err("Benchmark cancelled".into())
            }
            result = task => result,
        }
    };
    drop(tx);
    writer.join().map_err(|_| "display thread failed")?;
    if skipped {
        eprintln!(
            "Slow preview output: some live text was skipped. Recorded responses are unaffected."
        );
    }
    let run = result?;
    let s = &run.summary;
    let mut out = io::stdout().lock();
    if args.json || !out.is_terminal() {
        serde_json::to_writer(&mut out, &run)?;
        writeln!(out)?;
    } else {
        writeln!(
            out,
            "\nBenchmark results   {}   ·   {} requests",
            run.config.model(),
            run.rows.len()
        )?;
        writeln!(
            out,
            "{} in flight max · {} · {}",
            args.concurrency,
            if args.cold {
                "Cold (no warm-up)"
            } else {
                "Warm"
            },
            if args.unique_prompts {
                "Unique prompts"
            } else {
                "Repeated prompt"
            }
        )?;
        for (name, value, unit) in [
            ("Measured window", run.wall_ms, "ms"),
            ("Median load", run.median_load_ms, "ms"),
            ("Median prefill", run.median_prefill_ms, "ms"),
            ("Median decode", run.median_decode_ms, "ms"),
            ("Prefill speed", run.prefill_tps, "input tok/s"),
            ("Decode speed", run.decode_tps, "output tok/s"),
        ] {
            if let Some(v) = value {
                writeln!(out, "{name:<20}{v:>9.2} {unit}")?;
            }
        }
        writeln!(out, "Median first text   {:>9.1} ms", s.median_first)?;
        writeln!(out, "Median latency      {:>9.1} ms", s.median_latency)?;
        writeln!(out, "P95 latency         {:>9.1} ms", s.p95_latency)?;
        writeln!(
            out,
            "Throughput          {:>9.2} output tok/s",
            s.throughput
        )?;
        writeln!(out, "Saved runs/{}.json", run.id)?;
    }
    out.flush()?;
    Ok(())
}
