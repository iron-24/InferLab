//! Streaming OpenAI-compatible chat completions, including vLLM.
use super::*;
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use reqwest::{
    Url,
    header::{AUTHORIZATION, HeaderValue},
};
use serde_json::Value;

#[derive(Clone)]
pub(crate) struct Compatible {
    client: Client,
    base: String,
    usage: bool,
}

fn transport(e: reqwest::Error) -> Error {
    if e.is_timeout() {
        Error::Invalid("Server timed out. Check the endpoint or increase --timeout.")
    } else {
        Error::Invalid(
            "Could not reach the compatible server. Check --url, TLS and the server process.",
        )
    }
}

impl Compatible {
    pub fn new(url: &str, key: Option<String>, timeout: u64, usage: bool) -> Result<Self> {
        let invalid = || {
            Error::Invalid(
                "Use an HTTP(S) base URL without credentials, query or fragment, e.g. http://localhost:8000/v1",
            )
        };
        let mut url = Url::parse(url).map_err(|_| invalid())?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.host().is_none()
        {
            return Err(invalid());
        }
        if url.path() == "/" {
            url.set_path("/v1")
        }
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(key) = key {
            let local = url
                .host_str()
                .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
            if !local && url.scheme() != "https" {
                return Err(Error::Invalid(
                    "Use HTTPS or a localhost tunnel for authenticated connections.",
                ));
            }
            if key.trim().is_empty() {
                return Err(Error::Invalid("Empty API key"));
            }
            let mut auth = HeaderValue::from_str(&format!("Bearer {key}"))
                .map_err(|_| Error::Invalid("Invalid API key format"))?;
            auth.set_sensitive(true);
            headers.insert(AUTHORIZATION, auth);
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(timeout.min(10)))
            .timeout(Duration::from_secs(timeout))
            .build()
            .map_err(transport)?;
        Ok(Self {
            client,
            base: url.as_str().trim_end_matches('/').into(),
            usage,
        })
    }
    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Response> {
        let response = request.send().await.map_err(transport)?;
        match response.status().as_u16() {
            200..=299 => Ok(response),
            401 | 403 => Err(Error::Invalid(
                "Authentication failed. Check --api-key-env and server access.",
            )),
            404 => Err(Error::Invalid(
                "Endpoint or model unavailable. Check the API base URL and exact model ID.",
            )),
            400 | 422 => Err(Error::Invalid(
                "Request rejected. Check the model, chat template and token limit, or try --no-usage.",
            )),
            429 => Err(Error::Invalid(
                "Server rate limit reached. Reduce concurrency.",
            )),
            code => Err(Error::Compatible(code)),
        }
    }
}

#[derive(Deserialize)]
struct Catalog {
    data: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    id: String,
    owned_by: Option<String>,
}

impl InferenceRuntime for Compatible {
    type Session = (String, u32);
    fn metrics_base(&self) -> Option<&str> {
        Some(&self.base)
    }
    async fn discover(&self) -> Result<Discovery> {
        let response = self
            .send(self.client.get(format!("{}/models", self.base)))
            .await?;
        let data: Catalog = response
            .json()
            .await
            .map_err(|_| Error::Invalid("Expected a model list from /models. Check --url."))?;
        let vllm = data.data.iter().any(|entry| {
            entry
                .owned_by
                .as_deref()
                .is_some_and(|owner| owner.eq_ignore_ascii_case("vllm"))
        });
        let mut models: Vec<_> = data
            .data
            .into_iter()
            .map(|e| e.id)
            .filter(|id| !id.trim().is_empty() && !id.chars().any(char::is_control))
            .collect();
        models.sort();
        models.dedup();
        let mut capabilities = vec!["Streaming chat"];
        if self.usage {
            capabilities.push("Token counts when reported")
        }
        Ok(Discovery {
            engine: if vllm { "vLLM" } else { "OpenAI-compatible" },
            endpoint: self.base.clone(),
            models,
            capabilities,
        })
    }
    async fn open(
        &self,
        c: &BenchmarkConfig,
        _: Option<&mut dyn FnMut(PullProgress)>,
    ) -> Result<Session<Self::Session>> {
        Ok(Session {
            model: c.model().into(),
            digest: None,
            state: (c.model().into(), c.limit()),
        })
    }
    async fn sample(
        &self,
        state: &Self::Session,
        prompt: &str,
        _: Option<u32>,
        visible: &mut dyn FnMut(&str),
    ) -> Result<RequestSample> {
        let mut body = json!({"model":state.0,"messages":[{"role":"user","content":prompt}],"max_tokens":state.1,"temperature":0,"stream":true});
        if self.usage {
            body["stream_options"] = json!({"include_usage":true});
        }
        let request = self
            .client
            .post(format!("{}/chat/completions", self.base))
            .json(&body);
        let start = Instant::now();
        let response = self.send(request).await?;
        let mut events = response.bytes_stream().eventsource();
        let mut first = None;
        let mut text = String::new();
        let mut reason = None;
        let mut input_tokens = None;
        let mut tokens = None;
        while let Some(event) = events.next().await {
            let event = event.map_err(|_| {
                Error::Invalid("Stream interrupted. Check the connection or increase --timeout.")
            })?;
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            if event.data.trim() == "[DONE]" {
                return Ok(RequestSample {
                    request_prompt: None,
                    load_ms: None,
                    prefill_ms: None,
                    decode_ms: None,
                    first_ms: first.ok_or(Error::Invalid(
                        "No visible response. Check the chat template or raise --max-tokens.",
                    ))?,
                    latency_ms: elapsed,
                    tokens,
                    text,
                    reason,
                    input_tokens,
                });
            }
            let chunk: Value = serde_json::from_str(&event.data)
                .map_err(|_| Error::Invalid("Invalid JSON in chat stream"))?;
            if !chunk["error"].is_null() || event.event == "error" {
                return Err(Error::Invalid("Server reported an error during generation"));
            }
            let choice = &chunk["choices"][0];
            if let Some(delta) = choice["delta"]["content"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                first.get_or_insert(elapsed);
                text.push_str(delta);
                visible(delta);
            }
            if let Some(stop) = choice["finish_reason"].as_str() {
                if stop == "error" {
                    return Err(Error::Invalid("Generation failed"));
                }
                reason = Some(stop.to_owned());
            }
            let usage = &chunk["usage"];
            input_tokens = usage["prompt_tokens"].as_u64().or(input_tokens);
            tokens = usage["completion_tokens"]
                .as_u64()
                .filter(|n| *n > 0)
                .or(tokens);
        }
        Err(Error::Invalid("Incomplete chat stream (missing [DONE])"))
    }
}
