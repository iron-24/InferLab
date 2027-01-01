use super::*;
use serde::Serialize;

#[derive(Clone)]
pub struct Connection {
    port: u16,
    external: Option<compatible::Compatible>,
}
impl Default for Connection {
    fn default() -> Self {
        Self {
            port: 11434,
            external: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Discovery {
    pub engine: &'static str,
    pub endpoint: String,
    pub models: Vec<String>,
    pub capabilities: Vec<&'static str>,
}

impl Connection {
    pub fn compatible(url: &str, key: Option<String>, timeout: u64, usage: bool) -> Result<Self> {
        Ok(Self {
            external: Some(compatible::Compatible::new(url, key, timeout, usage)?),
            ..Self::default()
        })
    }
    pub fn mode(&self) -> Runtime {
        if self.external.is_some() {
            Runtime::External
        } else {
            Runtime::Ollama
        }
    }

    pub fn local(port: u16) -> Result<Self> {
        if port == 0 {
            return Err(Error::Invalid("port must be 1–65535"));
        }
        Ok(Self {
            port,
            external: None,
        })
    }
    pub async fn check(&self, mode: Runtime) -> Result<Discovery> {
        match mode {
            Runtime::Demo => Demo.discover().await,
            Runtime::Ollama => Ollama::local(self.port)?.discover().await,
            Runtime::External => {
                self.external
                    .as_ref()
                    .ok_or(Error::Invalid("Specify --url"))?
                    .discover()
                    .await
            }
        }
    }
    /// One explicit generation check. No model pulls, history or response text.
    pub async fn probe(&self, model: String) -> std::result::Result<bool, RunError> {
        let config = BenchmarkConfig::try_from(inferlab_core::RunRequest {
            mode: self.mode(),
            model,
            workload: Default::default(),
            prompt: "Reply with OK.".into(),
            count: 1,
            limit: 16,
        })?;
        async fn test<A: InferenceRuntime>(adapter: &A, c: &BenchmarkConfig) -> Result<bool> {
            let session = adapter.open(c, None).await?;
            let sample = adapter
                .sample(&session.state, c.prompt(), Some(0), &mut |_| {})
                .await?;
            Ok(sample.tokens.is_some())
        }
        Ok(match &self.external {
            Some(api) => test(api, &config).await?,
            None => test(&Ollama::local(self.port)?, &config).await?,
        })
    }

    pub async fn run(
        self,
        c: BenchmarkConfig,
        dir: &Path,
        progress: impl FnMut(BenchmarkState),
        visible: impl FnMut(&str),
        pull: Option<&mut dyn FnMut(PullProgress)>,
    ) -> std::result::Result<BenchmarkResult, RunError> {
        if c.mode() != Runtime::Demo && c.mode() != self.mode() {
            return Err("Select the connected runtime before running".into());
        }
        match c.mode() {
            Runtime::Demo => run_adapter(&Demo, c, dir, progress, visible, None).await,
            Runtime::Ollama => {
                run_adapter(&Ollama::local(self.port)?, c, dir, progress, visible, pull).await
            }
            Runtime::External => {
                run_adapter(
                    self.external.as_ref().ok_or("Specify --url")?,
                    c,
                    dir,
                    progress,
                    visible,
                    None,
                )
                .await
            }
        }
    }
}

/// The scheduler owns concurrency. Each adapter owns discovery, ID resolution
/// and the protocol for a single request. Sessions are shared read-only.
#[allow(async_fn_in_trait)]
pub trait InferenceRuntime {
    type Session;
    fn metrics_base(&self) -> Option<&str> {
        None
    }
    async fn discover(&self) -> Result<Discovery>;
    async fn open(
        &self,
        c: &BenchmarkConfig,
        pull: Option<&mut dyn FnMut(PullProgress)>,
    ) -> Result<Session<Self::Session>>;
    async fn sample(
        &self,
        session: &Self::Session,
        prompt: &str,
        index: Option<u32>,
        visible: &mut dyn FnMut(&str),
    ) -> Result<RequestSample>;
}
pub struct Session<T> {
    pub model: String,
    pub digest: Option<String>,
    pub state: T,
}

pub async fn run_adapter<A: InferenceRuntime>(
    adapter: &A,
    config: BenchmarkConfig,
    dir: &Path,
    mut progress: impl FnMut(BenchmarkState),
    visible: impl FnMut(&str),
    pull: Option<&mut dyn FnMut(PullProgress)>,
) -> std::result::Result<BenchmarkResult, RunError> {
    progress(BenchmarkState::Preparing);
    let session = adapter.open(&config, pull).await?;
    let single = config.workload().concurrency == 1;
    let visible = std::cell::RefCell::new(visible);
    inferlab_core::benchmark::execute_with_metrics(
        config.resolved(session.model),
        session.digest,
        dir,
        async |prompt, index| {
            adapter
                .sample(&session.state, prompt, index, &mut |chunk| {
                    if index.is_some_and(|i| single || i == 0) {
                        visible.borrow_mut()(chunk)
                    }
                })
                .await
        },
        progress,
        adapter.metrics_base(),
    )
    .await
}

pub(super) fn local_tag(id: &str) -> Result<String> {
    let (name, tag) = id.split_once(':').unwrap_or((id, "latest"));
    let valid = |s: &str| {
        s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    if !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || name.chars().count() > 91
        || !(1..=60).contains(&tag.chars().count())
        || !valid(name)
        || !valid(tag)
        || id.to_ascii_lowercase().contains("cloud")
    {
        return Err(Error::Invalid("expected a local Ollama model tag"));
    }
    Ok(format!("{name}:{tag}"))
}

impl InferenceRuntime for Ollama {
    type Session = Prepared;
    async fn discover(&self) -> Result<Discovery> {
        let mut models: Vec<_> = self
            .models()
            .await?
            .into_iter()
            .filter(|m| {
                m.remote_host.is_none() && m.remote_model.is_none() && local_tag(&m.name).is_ok()
            })
            .map(|m| m.name)
            .collect();
        models.sort();
        models.dedup();
        Ok(Discovery {
            engine: "Ollama",
            endpoint: self.base.clone(),
            models,
            capabilities: vec![
                "Streaming",
                "Token counts",
                "Stage timings",
                "Model downloads",
            ],
        })
    }
    async fn open(
        &self,
        c: &BenchmarkConfig,
        mut pull: Option<&mut dyn FnMut(PullProgress)>,
    ) -> Result<Session<Prepared>> {
        let state = self
            .prepare(c, pull.is_some(), |p| {
                if let Some(cb) = pull.as_mut() {
                    cb(p)
                }
            })
            .await?;
        Ok(Session {
            model: state.model.name.clone(),
            digest: state.model.digest.clone(),
            state,
        })
    }
    async fn sample(
        &self,
        state: &Prepared,
        prompt: &str,
        _: Option<u32>,
        visible: &mut dyn FnMut(&str),
    ) -> Result<RequestSample> {
        self.generate(state, prompt, visible).await
    }
}

struct Demo;
impl InferenceRuntime for Demo {
    type Session = u32;
    async fn discover(&self) -> Result<Discovery> {
        Ok(Discovery {
            engine: "Demo",
            endpoint: "Offline".into(),
            models: vec!["Simulator".into()],
            capabilities: vec!["Simulated measurements"],
        })
    }
    async fn open(
        &self,
        c: &BenchmarkConfig,
        _: Option<&mut dyn FnMut(PullProgress)>,
    ) -> Result<Session<u32>> {
        Ok(Session {
            model: "Simulator".into(),
            digest: None,
            state: c.limit(),
        })
    }
    async fn sample(
        &self,
        limit: &u32,
        _: &str,
        index: Option<u32>,
        visible: &mut dyn FnMut(&str),
    ) -> Result<RequestSample> {
        let row = demo(*limit, index.unwrap_or_default());
        visible(&row.text);
        Ok(row)
    }
}
