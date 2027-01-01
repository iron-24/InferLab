use super::Values;
use std::time::Duration;

pub(super) struct Metrics {
    client: reqwest::Client,
    url: String,
}
impl Metrics {
    pub fn new(base: &str) -> Option<Self> {
        // A fresh client never forwards inference credentials to a metrics route.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(200))
            .build()
            .ok()?;
        let root = base.strip_suffix("/v1").unwrap_or(base);
        Some(Self {
            client,
            url: format!("{root}/metrics"),
        })
    }
    pub async fn read(&self) -> Option<Values> {
        let mut response = self.client.get(&self.url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len() + chunk.len() > 2_097_152 {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        let data = parse(std::str::from_utf8(&bytes).ok()?);
        (!data.is_empty()).then_some(data)
    }
}

fn parse(text: &str) -> Values {
    let mut result = Values::new();
    for line in text.lines() {
        let Some(line) = line.strip_prefix("vllm:") else {
            continue;
        };
        let name = line.split(['{', ' ', '\t']).next().unwrap_or_default();
        let (key, scale) = match name {
            "num_requests_waiting" => ("server_waiting", 1.),
            "num_requests_running" => ("server_running", 1.),
            "kv_cache_usage_perc" | "gpu_cache_usage_perc" => ("server_kv_pct", 100.),
            "prefix_cache_queries_total" => ("queries", 1.),
            "prefix_cache_hits_total" => ("hits", 1.),
            _ => continue,
        };
        let tail = &line[name.len()..];
        let value = if tail.starts_with('{') {
            tail.rsplit_once('}').map(|(_, v)| v).unwrap_or_default()
        } else {
            tail
        };
        let Some(number) = value
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n >= 0.)
        else {
            continue;
        };
        if scale == 100. && number > 1. {
            continue;
        }
        let entry = result.entry(key.into()).or_insert(0.);
        if scale == 100. {
            *entry = entry.max(number * scale);
        } else {
            *entry += number;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combines_engines_and_ignores_labels_and_unknowns() {
        let v = parse(
            "vllm:num_requests_waiting{model_name=\"secret model\"} 3\nvllm:num_requests_waiting 2\nvllm:kv_cache_usage_perc 0.75\nvllm:kv_cache_usage_perc 0.5\nvllm:num_requests_running NaN\nvllm:num_requests_waiting_by_reason 10",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(v["server_waiting"], 5.);
        assert_eq!(v["server_kv_pct"], 75.);
    }
}
