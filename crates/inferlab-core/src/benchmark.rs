//! Bounded benchmarks and atomic history persistence.
use crate::{BenchmarkConfig, BenchmarkResult, BenchmarkState, RequestSample, Summary};
use futures_util::{StreamExt, TryStreamExt, stream};
use std::{io, path::Path};
use tempfile::NamedTempFile;

pub type RunError = Box<dyn std::error::Error + Send + Sync>;

fn median(values: &[f64]) -> f64 {
    let mid = values.len() / 2;
    values[mid].midpoint(values[(values.len() - 1) / 2])
}

impl Summary {
    pub fn calculate(rows: &[RequestSample]) -> Result<Self, &'static str> {
        if rows.is_empty() {
            return Err("no measured samples");
        }
        let mut first = Vec::with_capacity(rows.len());
        let mut total = Vec::with_capacity(rows.len());
        let mut tokens = Some(0.);
        for row in rows {
            if !row.latency_ms.is_finite()
                || row.latency_ms <= 0.
                || !(0.0..=row.latency_ms).contains(&row.first_ms)
                || row.tokens == Some(0)
            {
                return Err("invalid measurement");
            }
            first.push(row.first_ms);
            total.push(row.latency_ms);
            tokens = tokens.zip(row.tokens).map(|(sum, n)| sum + n as f64);
        }
        first.sort_unstable_by(f64::total_cmp);
        total.sort_unstable_by(f64::total_cmp);
        let throughput = tokens.map(|n| n * 1000. / total.iter().sum::<f64>());
        if throughput.is_some_and(|v| !v.is_finite() || v <= 0.) {
            return Err("invalid throughput");
        }
        Ok(Self {
            median_first: median(&first),
            median_latency: median(&total),
            p95_latency: total[(95 * rows.len()).div_ceil(100) - 1],
            throughput,
        })
    }
}

fn save(dir: &Path, run: &BenchmarkResult) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut tmp, run)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dir.join(format!("{}.json", run.id)))?;
    Ok(())
}

fn optional_median(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let mut v = values.collect::<Option<Vec<_>>>()?;
    v.sort_unstable_by(f64::total_cmp);
    Some(median(&v))
}

fn rate(values: impl Iterator<Item = (Option<u64>, Option<f64>)>) -> Option<f64> {
    let (mut tokens, mut ms) = (0., 0.);
    for (n, t) in values {
        tokens += n? as f64;
        ms += t?;
    }
    (ms > 0. && tokens > 0.).then(|| tokens * 1000. / ms)
}

/// Dropping the future drops all in-flight requests. No detached generation tasks.
pub async fn execute<E: Into<RunError>>(
    config: BenchmarkConfig,
    digest: Option<String>,
    dir: &Path,
    generate: impl AsyncFn(&str, Option<u32>) -> Result<RequestSample, E>,
    mut progress: impl FnMut(BenchmarkState),
) -> Result<BenchmarkResult, RunError> {
    let workload = config.workload();
    if !workload.cold {
        progress(BenchmarkState::WarmingUp);
        generate("Write a short greeting.", None)
            .await
            .map_err(Into::into)?;
    }
    let total = config.count();
    let prompts: Vec<_> = (1..=total)
        .map(|n| {
            if workload.unique_prompts {
                format!("[Request {n}] {}", config.prompt())
            } else {
                config.prompt().to_owned()
            }
        })
        .collect();
    let start = std::time::Instant::now();
    let mut indexed: Vec<_> = stream::iter(prompts.iter().enumerate())
        .map(|(i, prompt)| {
            progress(BenchmarkState::Running {
                completed: i as u32,
                total,
            });
            let future = generate(prompt, Some(i as u32));
            async move {
                let mut row = future.await.map_err(Into::into)?;
                if workload.unique_prompts {
                    row.request_prompt = Some(prompt.clone());
                }
                Ok::<_, RunError>((i, row))
            }
        })
        .buffer_unordered(workload.concurrency as usize)
        .try_collect()
        .await?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    indexed.sort_unstable_by_key(|(i, _)| *i);
    let rows: Vec<_> = indexed.into_iter().map(|(_, r)| r).collect();
    let mut summary = Summary::calculate(&rows)?;
    let wall_ms = if workload.concurrency == 1 {
        rows.iter().map(|r| r.latency_ms).sum()
    } else if config.mode() == crate::Runtime::Demo {
        // Simulate a worker taking the next job as soon as it becomes free.
        let mut lanes = vec![0_f64; workload.concurrency as usize];
        for row in &rows {
            *lanes.iter_mut().min_by(|a, b| a.total_cmp(b)).unwrap() += row.latency_ms;
        }
        lanes.into_iter().fold(0., f64::max)
    } else {
        elapsed
    };
    if workload.concurrency > 1 {
        summary.throughput = rows
            .iter()
            .map(|r| r.tokens.map(|n| n as f64))
            .sum::<Option<f64>>()
            .map(|n| n * 1000. / wall_ms);
    }
    let run = BenchmarkResult {
        schema_version: Some(if config.mode() == crate::Runtime::External {
            3
        } else {
            2
        }),
        wall_ms: Some(wall_ms),
        median_load_ms: optional_median(rows.iter().map(|r| r.load_ms)),
        median_prefill_ms: optional_median(rows.iter().map(|r| r.prefill_ms)),
        median_decode_ms: optional_median(rows.iter().map(|r| r.decode_ms)),
        prefill_tps: rate(rows.iter().map(|r| (r.input_tokens, r.prefill_ms))),
        decode_tps: rate(rows.iter().map(|r| (r.tokens, r.decode_ms))),
        id: uuid::Uuid::new_v4().simple().to_string(),
        date: chrono::Utc::now().to_rfc3339(),
        config,
        digest,
        host: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        rows,
        summary,
    };
    save(dir, &run)?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(first_ms: f64, latency_ms: f64, tokens: u64) -> RequestSample {
        RequestSample {
            request_prompt: None,
            load_ms: None,
            prefill_ms: None,
            decode_ms: None,
            first_ms,
            latency_ms,
            tokens: Some(tokens),
            text: "test".into(),
            input_tokens: None,
            reason: None,
        }
    }
    #[test]
    fn odd_even_and_weighted_rate() {
        let rows = [row(10., 300., 2), row(20., 100., 6), row(5., 200., 4)];
        let even = Summary::calculate(&rows[..2]).unwrap();
        assert_eq!(
            (
                even.median_first,
                even.median_latency,
                even.p95_latency,
                even.throughput
            ),
            (15., 200., 300., Some(20.))
        );
        let odd = Summary::calculate(&rows).unwrap();
        assert_eq!(
            (
                odd.median_first,
                odd.median_latency,
                odd.p95_latency,
                odd.throughput
            ),
            (10., 200., 300., Some(20.))
        );
    }
    #[test]
    fn nearest_rank_and_invalid_inputs() {
        let rows: Vec<_> = (1..=20).rev().map(|i| row(1., i as f64, 1)).collect();
        assert_eq!(Summary::calculate(&rows).unwrap().p95_latency, 19.);
        assert!(Summary::calculate(&[]).is_err());
        for sample in [
            row(0., 0., 1),
            row(2., 1., 1),
            row(f64::NAN, 1., 1),
            row(1., 2., 0),
        ] {
            assert!(Summary::calculate(&[sample]).is_err());
        }
    }
}
