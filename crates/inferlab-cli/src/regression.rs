//! Compare recorded runs without starting an engine or accessing credentials.
use inferlab_core::BenchmarkResult;
use serde_json::json;
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(clap::Args)]
pub struct Options {
    /// Reference single-run JSON.
    baseline: PathBuf,
    /// New single-run JSON with matching settings.
    candidate: PathBuf,
    /// Maximum increase in median latency, percent.
    #[arg(long, default_value_t = 10.0)]
    max_latency_pct: f64,
    /// Maximum increase in P95 latency, percent.
    #[arg(long, default_value_t = 10.0)]
    max_p95_pct: f64,
    /// Also require throughput to stay within this percentage of baseline.
    #[arg(long)]
    max_throughput_drop_pct: Option<f64>,
    /// Print a machine-readable verdict without prompts or model output.
    #[arg(long)]
    json: bool,
}

fn read(path: &Path) -> Result<BenchmarkResult, String> {
    let f = File::open(path).map_err(|e| format!("{} — {e}", path.display()))?;
    if f.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("Run file exceeds 32 MiB".into());
    }
    let r: BenchmarkResult = serde_json::from_reader(BufReader::new(f)).map_err(|_| {
        format!(
            "{} — expected a single InferLab run JSON file",
            path.display()
        )
    })?;
    if r.rows.len() != r.config.count() as usize || !r.failures.is_empty() {
        return Err("Cannot compare incomplete runs or runs with dropped requests".into());
    }
    if r.schema_version.is_some_and(|v| v > 4) {
        return Err("Unsupported run schema".into());
    }
    let calculated = inferlab_core::Summary::calculate(&r.rows).map_err(str::to_owned)?;
    for (actual, stated) in [
        (calculated.median_latency, r.summary.median_latency),
        (calculated.p95_latency, r.summary.p95_latency),
    ] {
        if stated <= 0. || (actual - stated).abs() > 1e-6 * actual {
            return Err("Latency summary disagrees with request samples".into());
        }
    }
    Ok(r)
}

struct Check {
    metric: &'static str,
    baseline: f64,
    candidate: f64,
    limit: f64,
    higher_is_better: bool,
}
impl Check {
    fn regression(&self) -> f64 {
        let change = (self.candidate - self.baseline) / self.baseline * 100.;
        if self.higher_is_better {
            -change
        } else {
            change
        }
    }
    fn passed(&self) -> bool {
        self.regression() <= self.limit + 1e-9
    }
}
fn compare(args: &Options) -> Result<Vec<Check>, String> {
    let a = read(&args.baseline)?;
    let b = read(&args.candidate)?;
    if a.config != b.config || a.digest != b.digest {
        return Err(
            "Model, digest, runtime or workload differs. Rerun with identical settings.".into(),
        );
    }
    let mut checks = vec![
        Check {
            metric: "median_latency_ms",
            baseline: a.summary.median_latency,
            candidate: b.summary.median_latency,
            limit: args.max_latency_pct,
            higher_is_better: false,
        },
        Check {
            metric: "p95_latency_ms",
            baseline: a.summary.p95_latency,
            candidate: b.summary.p95_latency,
            limit: args.max_p95_pct,
            higher_is_better: false,
        },
    ];
    if let Some(limit) = args.max_throughput_drop_pct {
        if limit > 100. {
            return Err("Throughput drop cannot exceed 100%".into());
        }
        let (baseline, candidate) = a
            .summary
            .throughput
            .zip(b.summary.throughput)
            .filter(|(x, y)| *x > 0. && *y > 0.)
            .ok_or("Throughput is unavailable for this comparison")?;
        checks.push(Check {
            metric: "output_tokens_per_second",
            baseline,
            candidate,
            limit,
            higher_is_better: true,
        });
    }
    if checks
        .iter()
        .any(|c| !c.limit.is_finite() || c.limit < 0. || !c.regression().is_finite())
    {
        return Err("Use finite, nonnegative thresholds and valid measurements".into());
    }
    Ok(checks)
}

pub fn run(args: &Options) -> ExitCode {
    let checks = match compare(args) {
        Ok(v) => v,
        Err(e) => {
            if args.json {
                println!("{}", json!({"status":"error","error":e}))
            } else {
                eprintln!("inferlab regress: {e}")
            }
            return ExitCode::from(2);
        }
    };
    let passed = checks.iter().all(Check::passed);
    let status = if passed { "pass" } else { "fail" };
    if args.json {
        let records:Vec<_>=checks.iter().map(|c|json!({"metric":c.metric,"baseline":c.baseline,"candidate":c.candidate,"regression_pct":c.regression(),"limit_pct":c.limit,"passed":c.passed()})).collect();
        println!("{}", json!({"status":status,"checks":records}));
    } else {
        for c in checks {
            println!(
                "{}  {}  {:.2} → {:.2}  regression {:+.2}%  limit {:.2}%",
                if c.passed() { "PASS" } else { "FAIL" },
                c.metric,
                c.baseline,
                c.candidate,
                c.regression(),
                c.limit
            );
        }
    }
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
