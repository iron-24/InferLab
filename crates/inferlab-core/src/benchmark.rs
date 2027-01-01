//! Bounded benchmarks and atomic history persistence.
use crate::{BenchmarkConfig, BenchmarkResult, BenchmarkState, RequestSample, Summary};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{io, path::Path, time::Duration};
use tempfile::NamedTempFile;
use tokio::time::{Instant, sleep_until};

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
    progress: impl FnMut(BenchmarkState),
) -> Result<BenchmarkResult, RunError> {
    execute_with_metrics(config, digest, dir, generate, progress, None).await
}

/// Only adapters supply a metrics base. Workload JSON cannot override it.
pub async fn execute_with_metrics<E: Into<RunError>>(
    config: BenchmarkConfig,
    digest: Option<String>,
    dir: &Path,
    generate: impl AsyncFn(&str, Option<u32>) -> Result<RequestSample, E>,
    mut progress: impl FnMut(BenchmarkState),
    api_base: Option<&str>,
) -> Result<BenchmarkResult, RunError> {
    let workload = config.workload();
    if !workload.cold {
        progress(BenchmarkState::WarmingUp);
        generate("Write a short greeting.", None)
            .await
            .map_err(Into::into)?;
    }
    let total = config.count();
    let plan = config.load.as_ref();
    let paced = plan.and_then(|p| p.requests_per_second);
    let prompts: Vec<_> = (0..total as usize)
        .map(|i| {
            let base = plan
                .and_then(|p| p.prompts.get(i))
                .map_or(config.prompt(), String::as_str);
            if workload.unique_prompts {
                format!("[Request {}] {base}", i + 1)
            } else {
                base.to_owned()
            }
        })
        .collect();
    let simulate = plan.is_some() && config.mode() == crate::Runtime::Demo;
    let sampler = if config.profile && config.mode() != crate::Runtime::Demo {
        Some(inferlab_telemetry::Sampler::start(api_base).await)
    } else {
        None
    };
    let mut windows = Vec::new();
    let start = Instant::now();
    let request = |i: usize| {
        let future = generate(&prompts[i], Some(i as u32));
        async move {
            let begin = config
                .profile
                .then(|| start.elapsed().as_secs_f64() * 1000.);
            let result: Result<RequestSample, RunError> = future.await.map_err(Into::into);
            if simulate && let Ok(row) = &result {
                tokio::time::sleep(Duration::from_secs_f64(row.latency_ms / 1000.)).await;
            }
            (
                i,
                result,
                begin.map(|start_ms| inferlab_telemetry::RequestWindow {
                    request: i as u32 + 1,
                    start_ms,
                    end_ms: start.elapsed().as_secs_f64() * 1000.,
                }),
            )
        }
    };
    let deadline = |i: u32| start + Duration::from_secs_f64(i as f64 / paced.unwrap_or(1) as f64);
    type Completion = (
        usize,
        Result<RequestSample, RunError>,
        Option<inferlab_telemetry::RequestWindow>,
    );
    let mut pending = FuturesUnordered::new();
    let mut indexed = Vec::new();
    let mut failures = Vec::new();
    let mut next = 0;
    while next < total || !pending.is_empty() {
        // Poll completions before a simultaneous arrival. Never build a backlog
        // or replay missed time slots in a burst.
        let capacity = pending.len() < workload.concurrency as usize;
        let finished: Option<Completion> = if next == total || (paced.is_none() && !capacity) {
            pending.next().await
        } else if paced.is_some() {
            tokio::select! {
                biased;
                done=pending.next(), if !pending.is_empty()=>done,
                _=sleep_until(deadline(next))=>None,
            }
        } else {
            None
        };
        if let Some((i, result, window)) = finished {
            if let Some(w) = window {
                windows.push(w);
            }
            match result {
                Ok(mut row) => {
                    if workload.unique_prompts || plan.is_some_and(|p| !p.prompts.is_empty()) {
                        row.request_prompt = Some(prompts[i].clone());
                    }
                    indexed.push((i, row));
                }
                Err(error) if plan.is_some() => failures.push(crate::RequestFailure {
                    request: i as u32 + 1,
                    error: error.to_string().chars().take(512).collect(),
                    dropped: false,
                }),
                Err(error) => return Err(error),
            }
        } else {
            progress(BenchmarkState::Running {
                completed: next,
                total,
            });
            let late = paced.is_some() && Instant::now() >= deadline(next + 1);
            if !capacity || late {
                failures.push(crate::RequestFailure {
                    request: next + 1,
                    dropped: true,
                    error: if late {
                        "Missed arrival deadline"
                    } else {
                        "Concurrency limit reached"
                    }
                    .into(),
                });
            } else {
                pending.push(request(next as usize));
            }
            next += 1;
        }
    }
    // Count the full offered window, including its last interval and any drain.
    if paced.is_some() {
        sleep_until(deadline(total)).await;
    }
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    failures.sort_by_key(|f| f.request);
    if indexed.is_empty() {
        return Err(format!(
            "No successful requests out of {total}. First failure: {}",
            failures[0].error
        )
        .into());
    }
    indexed.sort_unstable_by_key(|(i, _)| *i);
    let rows: Vec<_> = indexed.into_iter().map(|(_, r)| r).collect();
    let mut summary = Summary::calculate(&rows)?;
    let wall_ms = if plan.is_some() {
        elapsed
    } else if workload.concurrency == 1 {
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
    if workload.concurrency > 1 || plan.is_some() {
        summary.throughput = rows
            .iter()
            .map(|r| r.tokens.map(|n| n as f64))
            .sum::<Option<f64>>()
            .map(|n| n * 1000. / wall_ms);
    }
    let profile = if let Some(sampler) = sampler {
        windows.sort_by_key(|w| w.request);
        Some(
            sampler
                .finish(
                    elapsed,
                    windows,
                    config.mode() == crate::Runtime::External,
                    rows.iter().map(|r| r.tokens).sum(),
                )
                .await,
        )
    } else {
        None
    };
    let run = BenchmarkResult {
        profile,
        failures,
        schema_version: Some(if plan.is_some() {
            4
        } else if config.mode() == crate::Runtime::External {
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

    fn load_config(plan: serde_json::Value) -> Result<BenchmarkConfig, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "model":"local","mode":"ollama","prompt":"example","cold":true,
            "count":4,"limit":16,"load":plan
        }))
    }

    #[test]
    fn reject_invalid_recipes() {
        for plan in [
            serde_json::json!({"requests_per_second":0}),
            serde_json::json!({"requests_per_second":51}),
            serde_json::json!({"prompts":["one"]}),
            serde_json::json!({"prompts":["one","two","three"," "]}),
        ] {
            assert!(load_config(plan).is_err());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn fixed_rate_drops_busy_slots_without_backlog() {
        let dir = tempfile::tempdir().unwrap();
        let config = load_config(serde_json::json!({"requests_per_second":4})).unwrap();
        let run = execute(
            config,
            None,
            dir.path(),
            async |_, _| {
                tokio::time::sleep(Duration::from_millis(400)).await;
                Ok::<_, RunError>(row(10., 400., 2))
            },
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(run.rows.len(), 2);
        assert_eq!(
            run.failures.iter().map(|f| f.request).collect::<Vec<_>>(),
            [2, 4]
        );
        assert!(run.failures.iter().all(|f| f.dropped));
        assert!((run.wall_ms.unwrap() - 1000.).abs() < 2.);
        assert!((run.summary.throughput.unwrap() - 4.).abs() < 0.01);
    }

    #[tokio::test(start_paused = true)]
    async fn dataset_preserves_partial_failures_and_successful_timings() {
        let dir = tempfile::tempdir().unwrap();
        let config = load_config(serde_json::json!({"prompts":["A","B","C","D"]})).unwrap();
        let run = execute(
            config,
            None,
            dir.path(),
            async |prompt, _| {
                tokio::time::sleep(Duration::from_millis(20)).await;
                if prompt == "B" {
                    return Err("synthetic failure");
                }
                Ok(row(5., 20., 2))
            },
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(run.rows.len(), 3);
        assert_eq!(run.rows[1].request_prompt.as_deref(), Some("C"));
        assert_eq!(run.failures[0].request, 2);
        assert!(!run.failures[0].dropped);
        assert_eq!(run.summary.median_latency, 20.);
        let saved = std::fs::read(dir.path().join(format!("{}.json", run.id))).unwrap();
        assert_eq!(
            serde_json::from_slice::<BenchmarkResult>(&saved).unwrap(),
            run
        );
    }
}
