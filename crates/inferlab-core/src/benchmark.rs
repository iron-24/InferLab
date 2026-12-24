//! Sequential warm benchmarks and atomic history persistence.
use crate::{BenchmarkConfig, BenchmarkResult, BenchmarkState, RequestSample, Summary};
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
        let mut tokens = 0.;
        for row in rows {
            if !row.latency_ms.is_finite()
                || row.latency_ms <= 0.
                || !(0.0..=row.latency_ms).contains(&row.first_ms)
                || row.tokens == 0
            {
                return Err("invalid measurement");
            }
            first.push(row.first_ms);
            total.push(row.latency_ms);
            tokens += row.tokens as f64;
        }
        first.sort_unstable_by(f64::total_cmp);
        total.sort_unstable_by(f64::total_cmp);
        let throughput = tokens * 1000. / total.iter().sum::<f64>();
        if !throughput.is_finite() || throughput <= 0. {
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

/// The generator receives None for warm-up, then zero-based sample indices.
/// Only a fully persisted run is returned. Progress callbacks run between requests.
pub async fn sequential<E: Into<RunError>>(
    config: BenchmarkConfig,
    digest: Option<String>,
    dir: &Path,
    mut generate: impl AsyncFnMut(&str, Option<u32>) -> Result<RequestSample, E>,
    mut progress: impl FnMut(BenchmarkState),
) -> Result<BenchmarkResult, RunError> {
    progress(BenchmarkState::WarmingUp);
    generate("Write a short greeting.", None)
        .await
        .map_err(Into::into)?;
    let total = config.count();
    let mut rows = Vec::with_capacity(total as usize);
    for completed in 0..total {
        progress(BenchmarkState::Running { completed, total });
        rows.push(
            generate(config.prompt(), Some(completed))
                .await
                .map_err(Into::into)?,
        );
    }
    let summary = Summary::calculate(&rows)?;
    let run = BenchmarkResult {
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
            first_ms,
            latency_ms,
            tokens,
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
            (15., 200., 300., 20.)
        );
        let odd = Summary::calculate(&rows).unwrap();
        assert_eq!(
            (
                odd.median_first,
                odd.median_latency,
                odd.p95_latency,
                odd.throughput
            ),
            (10., 200., 300., 20.)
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
