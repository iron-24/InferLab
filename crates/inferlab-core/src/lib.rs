//! Shared contracts for benchmarks and Python-compatible history.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Demo,
    Ollama,
    External,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workload {
    pub concurrency: u32,
    pub cold: bool,
    pub unique_prompts: bool,
}
impl Default for Workload {
    fn default() -> Self {
        Self {
            concurrency: 1,
            cold: false,
            unique_prompts: false,
        }
    }
}
impl Workload {
    fn standard(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunRequest {
    #[serde(flatten)]
    pub workload: Workload,
    pub mode: Runtime,
    #[serde(default)]
    pub model: String,
    pub prompt: String,
    pub count: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WireRequest")]
pub struct BenchmarkConfig {
    #[serde(flatten, skip_serializing_if = "Workload::standard")]
    workload: Workload,
    #[serde(skip_serializing_if = "Option::is_none")]
    load: Option<LoadPlan>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    profile: bool,
    mode: Runtime,
    model: String,
    prompt: String,
    count: u32,
    limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadPlan {
    #[serde(default)]
    pub requests_per_second: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompts: Vec<String>,
}

#[derive(Deserialize)]
struct WireRequest {
    #[serde(default)]
    profile: bool,
    load: Option<LoadPlan>,
    #[serde(flatten)]
    request: RunRequest,
}

impl TryFrom<WireRequest> for BenchmarkConfig {
    type Error = &'static str;
    fn try_from(wire: WireRequest) -> Result<Self, Self::Error> {
        let mut config = Self::try_from(wire.request)?;
        config.profile = wire.profile;
        if let Some(plan) = wire.load {
            if plan
                .requests_per_second
                .is_some_and(|rate| !(1..=50).contains(&rate))
            {
                return Err("rate must be 1–50 requests per second");
            }
            if !plan.prompts.is_empty()
                && (plan.prompts.len() != config.count as usize
                    || plan
                        .prompts
                        .iter()
                        .any(|p| !(1..=4000).contains(&p.trim().chars().count())))
            {
                return Err(
                    "provide one nonempty dataset prompt per request, up to 4000 characters each",
                );
            }
            config.load = Some(plan);
        }
        Ok(config)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestFailure {
    pub request: u32,
    pub error: String,
    pub dropped: bool,
}

impl BenchmarkConfig {
    pub fn with_profiling(mut self, enabled: bool) -> Self {
        self.profile = enabled;
        self
    }
    pub fn workload(&self) -> Workload {
        self.workload
    }
    pub fn mode(&self) -> Runtime {
        self.mode
    }
    /// Record the model ID resolved by the selected adapter.
    pub fn resolved(mut self, id: String) -> Self {
        self.model = id;
        self
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
    pub fn count(&self) -> u32 {
        self.count
    }
    pub fn limit(&self) -> u32 {
        self.limit
    }
}

impl TryFrom<RunRequest> for BenchmarkConfig {
    type Error = &'static str;
    fn try_from(r: RunRequest) -> Result<Self, Self::Error> {
        if !(1..=50).contains(&r.count) {
            return Err("requests must be 1–50");
        }
        if !(8..=512).contains(&r.limit) {
            return Err("token cap must be 8–512");
        }
        if !(1..=4000).contains(&r.prompt.trim().chars().count()) {
            return Err("provide 1–4000 prompt characters");
        }
        if !(1..=r.count).contains(&r.workload.concurrency) {
            return Err("concurrency must be between 1 and the request count");
        }
        let model = if r.mode == Runtime::Demo {
            "Simulator".to_owned()
        } else {
            r.model
        };
        if model.trim().is_empty() || model.chars().any(char::is_control) {
            return Err("provide a model identifier");
        }
        Ok(Self {
            mode: r.mode,
            workload: r.workload,
            load: None,
            profile: false,
            model,
            prompt: r.prompt,
            count: r.count,
            limit: r.limit,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestSample {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefill_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decode_ms: Option<f64>,

    /// Elapsed milliseconds until the first nonempty visible chunk.
    pub first_ms: f64,
    pub latency_ms: f64,
    pub tokens: Option<u64>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// All latency statistics are in milliseconds.
    pub median_first: f64,
    pub median_latency: f64,
    pub p95_latency: f64,
    /// Output tokens per end-to-end request second, including prompt processing.
    pub throughput: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<inferlab_telemetry::Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_load_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_prefill_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_decode_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefill_tps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decode_tps: Option<f64>,

    pub id: String,
    pub date: String,
    pub config: BenchmarkConfig,
    pub digest: Option<String>,
    pub host: String,
    pub rows: Vec<RequestSample>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<RequestFailure>,
    #[serde(flatten)]
    pub summary: Summary,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BenchmarkState {
    Pending,
    Preparing,
    WarmingUp,
    Running { completed: u32, total: u32 },
    Completed(Box<BenchmarkResult>),
    Failed(String),
    Cancelled,
}
pub mod benchmark;
