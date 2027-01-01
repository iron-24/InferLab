//! Opt-in samples from the benchmark client and a compatible server.
#[cfg(target_os = "macos")]
mod apple;
mod local;
mod vllm;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};
use tokio::{sync::oneshot, time::Instant};
type Values = BTreeMap<String, f64>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub ms: f64,
    pub values: Values,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestWindow {
    pub request: u32,
    pub start_ms: f64,
    pub end_ms: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub mean: f64,
    pub peak: f64,
    pub count: usize,
}
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub duration_ms: f64,
    pub points: Vec<Point>,
    pub requests: Vec<RequestWindow>,
    pub metrics: BTreeMap<String, Stats>,
    pub notes: Vec<String>,
    pub prefix_hit_pct: Option<f64>,
    pub client_gpu_joules: Option<f64>,
    pub tokens_per_client_gpu_joule: Option<f64>,
}

impl Profile {
    fn summarize(&mut self, server: bool, tokens: Option<u64>) {
        if let (Some(a), Some(b)) = (self.points.first(), self.points.last()) {
            let delta = |key: &str| Some(*b.values.get(key)? - *a.values.get(key)?);
            if let (Some(q), Some(h)) = (delta("queries"), delta("hits"))
                && q > 0.
                && (0.0..=q).contains(&h)
            {
                self.prefix_hit_pct = Some(h * 100. / q);
            }
        }
        for sample in &mut self.points {
            sample.values.remove("queries");
            sample.values.remove("hits");
            for (key, v) in &sample.values {
                let stat = self.metrics.entry(key.clone()).or_insert(Stats {
                    mean: 0.,
                    peak: *v,
                    count: 0,
                });
                stat.count += 1;
                stat.mean += (v - stat.mean) / stat.count as f64;
                stat.peak = stat.peak.max(*v);
            }
        }
        if !self.metrics.contains_key("client_gpu_pct") {
            self.notes.push("Client GPU counters unavailable.".into())
        }
        if server
            && !self.metrics.keys().any(|k| k.starts_with("server_"))
            && self.prefix_hit_pct.is_none()
        {
            self.notes
                .push("No vLLM counters available from the server metrics endpoint.".into());
        }
        if self.points.len() < 4 {
            self.notes
                .push("Short sample window. Use a longer workload to see trends.".into());
        }
        if self
            .metrics
            .values()
            .any(|s| s.count + 1 < self.points.len())
        {
            self.notes
                .push("Some counters have gaps. Summaries use available samples.".into());
        }
        if self
            .points
            .iter()
            .filter(|p| p.values.get("client_gpu_pct").is_some_and(|v| *v >= 95.))
            .count()
            >= 3
        {
            self.notes.push("Client GPU activity reached 95% or higher in multiple samples. Check other GPU workloads.".into());
        }
        if self
            .metrics
            .get("server_waiting")
            .is_some_and(|s| s.peak > 0.)
        {
            self.notes.push(
                "The server reported waiting requests. Compare queue peaks with slow requests."
                    .into(),
            );
        }
        if self
            .metrics
            .get("server_kv_pct")
            .is_some_and(|s| s.peak >= 90.)
        {
            self.notes.push(
                "Server KV cache reached at least 90%. Try a shorter context or lower concurrency."
                    .into(),
            );
        }
        // Never attribute local board power to a remote API. Require a complete
        // multi-second series with no large gaps for the trapezoidal estimate.
        if !server && self.duration_ms >= 2000. && self.points.len() >= 5 {
            let energy: Option<f64> = self
                .points
                .windows(2)
                .map(|pair| {
                    let dt = pair[1].ms - pair[0].ms;
                    let a = pair[0].values.get("client_power_w")?;
                    let b = pair[1].values.get("client_power_w")?;
                    (dt <= 750. && *a > 0. && *b > 0.).then_some(dt * (a + b) / 2000.)
                })
                .sum();
            self.client_gpu_joules = energy.filter(|v| *v > 0.);
            self.tokens_per_client_gpu_joule = tokens
                .zip(self.client_gpu_joules)
                .map(|(n, j)| n as f64 / j);
        }
    }
}

struct Sources {
    local: local::Local,
    api: Option<vllm::Metrics>,
}
impl Sources {
    async fn read(&mut self) -> Values {
        let api = &self.api;
        let (mut values, remote) = tokio::join!(self.local.read(), async {
            match api {
                Some(m) => m.read().await,
                None => None,
            }
        });
        if let Some(counters) = remote {
            values.extend(counters)
        }
        values
    }
}

pub struct Sampler {
    stop: oneshot::Sender<f64>,
    task: tokio::task::JoinHandle<Profile>,
}
impl Sampler {
    pub async fn start(base: Option<&str>) -> Self {
        let mut sources = Sources {
            local: local::Local::default(),
            api: base.and_then(vllm::Metrics::new),
        };
        let first = sources.read().await;
        if !first
            .keys()
            .any(|k| k.starts_with("server_") || k == "hits" || k == "queries")
        {
            sources.api = None
        }
        let (stop, mut rx) = oneshot::channel::<f64>();
        let start = Instant::now();
        let task = tokio::spawn(async move {
            let mut report = Profile::default();
            report.points.push(Point {
                ms: 0.,
                values: first,
            });
            let mut interval = tokio::time::interval_at(
                start + Duration::from_millis(250),
                Duration::from_millis(250),
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                 biased;
                 done=&mut rx=>{
                  if let Ok(ms)=done{
                   report.duration_ms=ms;
                   report.points.retain(|p|p.ms<ms);
                   report.points.push(Point{ms,values:sources.read().await});
                  }
                  break;
                 }
                 _=interval.tick(),if report.points.len()<1200=>{
                  let values=sources.read().await;
                  report.points.push(Point{ms:start.elapsed().as_secs_f64()*1000.,values});
                 }
                }
            }
            if report.points.len() > 1200 {
                report
                    .notes
                    .push("Sampling limit reached. The middle of this run has gaps.".into());
            }
            report
        });
        Self { stop, task }
    }
    pub async fn finish(
        self,
        elapsed: f64,
        windows: Vec<RequestWindow>,
        server: bool,
        tokens: Option<u64>,
    ) -> Profile {
        let _ = self.stop.send(elapsed);
        let mut report = self.task.await.unwrap_or_default();
        report.requests = windows;
        report.summarize(server, tokens);
        report
    }
}

/// Probe optional vLLM metrics without attaching inference credentials.
pub async fn has_vllm_metrics(base: &str) -> bool {
    match vllm::Metrics::new(base) {
        Some(metrics) => metrics.read().await.is_some(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn derives_interval_cache_efficiency_and_limits_power_to_local() {
        for server in [true, false] {
            let mut profile = Profile {
                duration_ms: 2000.,
                ..Default::default()
            };
            for i in 0..=8 {
                profile.points.push(Point {
                    ms: i as f64 * 250.,
                    values: Values::from([
                        ("queries".into(), 100. + 2. * i as f64),
                        ("hits".into(), 70. + i as f64),
                        ("client_power_w".into(), 50.),
                    ]),
                });
            }
            profile.summarize(server, Some(200));
            assert_eq!(profile.prefix_hit_pct, Some(50.));
            assert_eq!(profile.tokens_per_client_gpu_joule, (!server).then_some(2.));
            assert!(!profile.metrics.contains_key("queries"));
        }
    }
}
