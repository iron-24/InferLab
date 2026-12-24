//! Asynchronous local Ollama adapter.
use inferlab_core::{BenchmarkConfig, RequestSample, Runtime};
use reqwest::{Client, Response, redirect::Policy};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Ollama request failed (is Ollama running?): {0}")]
    Http(#[from] reqwest::Error),
    #[error("invalid Ollama stream: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Ollama: {0}")]
    Provider(String),
    #[error("{0}")]
    Invalid(&'static str),
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Deserialize)]
pub struct Model {
    pub name: String,
    pub digest: Option<String>,
    pub remote_host: Option<String>,
    pub remote_model: Option<String>,
}
#[derive(Deserialize)]
struct Tags {
    models: Vec<Model>,
}
#[derive(Debug, Deserialize)]
pub struct PullProgress {
    pub status: String,
    pub total: Option<u64>,
    pub completed: Option<u64>,
}
#[derive(Deserialize)]
struct Generation {
    load_duration: Option<u64>,
    prompt_eval_duration: Option<u64>,
    eval_duration: Option<u64>,
    response: Option<String>,
    done: Option<bool>,
    eval_count: Option<u64>,
    prompt_eval_count: Option<u64>,
    done_reason: Option<String>,
}

/// A checked local model and its generation options.
#[derive(Debug)]
pub struct Prepared {
    model: Model,
    limit: u32,
}
impl Prepared {
    pub fn model(&self) -> &Model {
        &self.model
    }
}

#[derive(Clone)]
pub struct Ollama {
    client: Client,
    base: String,
}
impl Ollama {
    pub fn new() -> Result<Self> {
        Self::local(11434)
    }
    fn local(port: u16) -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(180))
                .build()?,
            base: format!("http://127.0.0.1:{port}/api"),
        })
    }
    pub async fn models(&self) -> Result<Vec<Model>> {
        Ok(checked(
            self.client
                .get(format!("{}/tags", self.base))
                .send()
                .await?,
        )
        .await?
        .json::<Tags>()
        .await?
        .models)
    }
    /// Pulling missing weights requires explicit opt-in.
    pub async fn prepare(
        &self,
        c: &BenchmarkConfig,
        allow_pull: bool,
        mut progress: impl FnMut(PullProgress),
    ) -> Result<Prepared> {
        if c.mode() != Runtime::Ollama {
            return Err(Error::Invalid("expected an Ollama configuration"));
        }
        let find = |models: Vec<Model>| models.into_iter().find(|m| m.name == c.model());
        let mut model = find(self.models().await?);
        if model.is_none() && allow_pull {
            let res = self
                .client
                .post(format!("{}/pull", self.base))
                .json(&json!({"model":c.model(),"stream":true}))
                .send()
                .await?;
            events(res, |p: PullProgress| {
                let done = p.status == "success";
                progress(p);
                Ok(done.then_some(()))
            })
            .await?;
            model = find(self.models().await?);
        }
        let model = model.ok_or(Error::Invalid("model not installed; check ollama list"))?;
        if model.remote_host.is_some() || model.remote_model.is_some() {
            return Err(Error::Invalid("select a local model"));
        }
        Ok(Prepared {
            model,
            limit: c.limit(),
        })
    }
    /// The callback executes inline. Keep it fast during timed runs.
    pub async fn generate(
        &self,
        p: &Prepared,
        prompt: &str,
        mut visible: impl FnMut(&str),
    ) -> Result<RequestSample> {
        let request=self.client.post(format!("{}/generate",self.base)).json(&json!({"model":p.model.name,"prompt":prompt,"stream":true,"options":{"num_predict":p.limit,"temperature":0,"seed":42}}));
        let mut first = None;
        let mut text = String::new();
        let start = Instant::now();
        events(request.send().await?, |e: Generation| {
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            if let Some(s) = e.response.filter(|s| !s.is_empty()) {
                first.get_or_insert(elapsed);
                text.push_str(&s);
                visible(&s);
            }
            if e.done != Some(true) {
                return Ok(None);
            }
            Ok(Some(RequestSample {
                request_prompt: None,
                load_ms: e.load_duration.map(|n| n as f64 / 1e6),
                prefill_ms: e.prompt_eval_duration.map(|n| n as f64 / 1e6),
                decode_ms: e.eval_duration.map(|n| n as f64 / 1e6),
                first_ms: first.ok_or(Error::Invalid("no visible output"))?,
                latency_ms: elapsed,
                tokens: e
                    .eval_count
                    .filter(|n| *n > 0)
                    .ok_or(Error::Invalid("missing output token count"))?,
                text: std::mem::take(&mut text),
                reason: e.done_reason,
                input_tokens: e.prompt_eval_count,
            }))
        })
        .await
    }
}
async fn checked(res: Response) -> Result<Response> {
    if !res.status().is_success() {
        let status = res.status();
        return Err(Error::Provider(format!(
            "{status}: {}",
            res.text().await?.chars().take(1000).collect::<String>()
        )));
    }
    Ok(res)
}

// Frame bytes before decoding so a chunk may split even a UTF-8 character.
async fn events<E: DeserializeOwned, T>(
    res: Response,
    mut consume: impl FnMut(E) -> Result<Option<T>>,
) -> Result<T> {
    let mut res = checked(res).await?;
    let mut line = Vec::new();
    loop {
        let chunk = res.chunk().await?;
        let eof = chunk.is_none();
        let bytes = chunk.as_deref().unwrap_or(b"\n");
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            if line.len() + part.len() > 1024 * 1024 {
                return Err(Error::Invalid("oversized Ollama event"));
            }
            line.extend_from_slice(part);
            if !line.ends_with(b"\n") {
                continue;
            }
            if !line.iter().all(u8::is_ascii_whitespace) {
                let event: serde_json::Value = serde_json::from_slice(&line)?;
                if let Some(error) = event["error"].as_str() {
                    return Err(Error::Provider(error.into()));
                }
                if let Some(result) = consume(serde_json::from_value(event)?)? {
                    return Ok(result);
                }
            }
            line.clear();
        }
        if eof {
            return Err(Error::Invalid("incomplete Ollama stream"));
        }
    }
}
#[cfg(test)]
mod tests;

use inferlab_core::{
    BenchmarkResult, BenchmarkState,
    benchmark::{RunError, execute},
};
use std::path::Path;

/// Runs installed models only. Demo never connects to Ollama.
pub async fn benchmark(
    config: BenchmarkConfig,
    dir: &Path,
    progress: impl FnMut(BenchmarkState),
) -> std::result::Result<BenchmarkResult, RunError> {
    benchmark_with_output(config, dir, progress, |_| {}).await
}

/// Forwards measured response chunks only. Keep this callback nonblocking.
pub async fn benchmark_with_output(
    config: BenchmarkConfig,
    dir: &Path,
    mut progress: impl FnMut(BenchmarkState),
    visible: impl FnMut(&str),
) -> std::result::Result<BenchmarkResult, RunError> {
    progress(BenchmarkState::Preparing);
    match config.mode() {
        Runtime::Demo => {
            let limit = config.limit();
            let single = config.workload().concurrency == 1;
            let visible = std::cell::RefCell::new(visible);
            execute(
                config,
                None,
                dir,
                async |_, index| {
                    let row = demo(limit, index.unwrap_or_default());
                    if index.is_some_and(|i| single || i == 0) {
                        visible.borrow_mut()(&row.text);
                    }
                    Ok::<_, Error>(row)
                },
                progress,
            )
            .await
        }
        Runtime::Ollama => run_local(&Ollama::new()?, config, dir, progress, visible).await,
    }
}

async fn run_local(
    client: &Ollama,
    config: BenchmarkConfig,
    dir: &Path,
    progress: impl FnMut(BenchmarkState),
    visible: impl FnMut(&str),
) -> std::result::Result<BenchmarkResult, RunError> {
    let prepared = client.prepare(&config, false, |_| {}).await?;
    run_prepared(client, prepared, config, dir, progress, visible).await
}

/// The dashboard offers automatic downloads. The CLI stays installed-only.
pub async fn dashboard_benchmark(
    config: BenchmarkConfig,
    dir: &Path,
    mut progress: impl FnMut(BenchmarkState),
    pull: impl FnMut(PullProgress),
) -> std::result::Result<BenchmarkResult, RunError> {
    if config.mode() == Runtime::Demo {
        return benchmark(config, dir, progress).await;
    }
    progress(BenchmarkState::Preparing);
    let client = Ollama::new()?;
    let prepared = client.prepare(&config, true, pull).await?;
    run_prepared(&client, prepared, config, dir, progress, |_| {}).await
}

async fn run_prepared(
    client: &Ollama,
    prepared: Prepared,
    config: BenchmarkConfig,
    dir: &Path,
    progress: impl FnMut(BenchmarkState),
    visible: impl FnMut(&str),
) -> std::result::Result<BenchmarkResult, RunError> {
    let single = config.workload().concurrency == 1;
    let visible = std::cell::RefCell::new(visible);
    execute(
        config,
        prepared.model().digest.clone(),
        dir,
        async |prompt, index| {
            client
                .generate(&prepared, prompt, |chunk| {
                    if index.is_some_and(|i| single || i == 0) {
                        visible.borrow_mut()(chunk)
                    }
                })
                .await
        },
        progress,
    )
    .await
}

fn demo(limit: u32, i: u32) -> RequestSample {
    let first_ms = [94., 86., 109., 91., 98.][i as usize % 5];
    let tokens = limit.min(40 + i % 8);
    RequestSample {
        request_prompt: None,
        load_ms: None,
        prefill_ms: None,
        decode_ms: None,
        first_ms,
        latency_ms: first_ms + f64::from(tokens * (18 + i % 4)),
        tokens: tokens.into(),
        text: "Simulated output. No model was called.".into(),
        reason: None,
        input_tokens: None,
    }
}
