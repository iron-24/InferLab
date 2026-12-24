//! Shared contracts for sequential benchmarks and Python-compatible history.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Demo,
    Ollama,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunRequest {
    pub mode: Runtime,
    #[serde(default)]
    pub model: String,
    pub prompt: String,
    pub count: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RunRequest")]
pub struct BenchmarkConfig {
    mode: Runtime,
    model: String,
    prompt: String,
    count: u32,
    limit: u32,
}

impl BenchmarkConfig {
    pub fn mode(&self) -> Runtime {
        self.mode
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
        let model = match r.mode {
            Runtime::Demo => "Simulator".to_owned(),
            Runtime::Ollama => {
                let (name, tag) = r.model.split_once(':').unwrap_or((&r.model, "latest"));
                let valid = |s: &str| {
                    s.chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
                };
                if !name.starts_with(|c: char| c.is_ascii_alphanumeric())
                    || name.chars().count() > 91
                    || !(1..=60).contains(&tag.chars().count())
                    || !valid(name)
                    || !valid(tag)
                    || r.model.to_ascii_lowercase().contains("cloud")
                {
                    return Err("expected a local Ollama model tag");
                }
                format!("{name}:{tag}")
            }
        };
        Ok(Self {
            mode: r.mode,
            model,
            prompt: r.prompt,
            count: r.count,
            limit: r.limit,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestSample {
    /// Elapsed milliseconds until the first nonempty visible chunk.
    pub first_ms: f64,
    pub latency_ms: f64,
    pub tokens: u64,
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
    pub throughput: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkResult {
    pub id: String,
    pub date: String,
    pub config: BenchmarkConfig,
    pub digest: Option<String>,
    pub host: String,
    pub rows: Vec<RequestSample>,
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
