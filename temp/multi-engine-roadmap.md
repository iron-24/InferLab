# InferLab roadmap · Multi-engine benchmarking

Ease of use comes first. Aim for a first successful benchmark within two minutes when a server is already running. A new user should be able to download, connect, select a model and run a preset without editing a file. Keep Demo available offline, avoid surprising downloads and put advanced settings behind useful defaults.

Update the relevant milestone after each verified change. Mark a phase complete only when its acceptance check passes. The earlier [Rust migration](../docs/rust-migration.md) covers phases 1–8.

Phase 9 and its dashboard layout fix have been implemented and verified locally. The published implementation currently covers phases 1–8. Phase 10 is the next implementation milestone.

## [x] 9. Runtime abstraction and connections

Let users check a connection, see available models and understand supported features before benchmarking. Separate connection settings from workloads. Route Demo and native Ollama through a common interface. Move tag rules out of core, preserve provider-specific IDs and keep existing commands working.

**Check** — Run a fake adapter with a namespaced model through the unchanged scheduler. Verify discovery, connection failures, offline Demo, native Ollama and legacy history. Keep remote credentials and HTTP compatibility work in phase 10.

**Verified** — 27 Rust tests passed, including an external test adapter using a namespaced ID, native tag validation, model filtering, legacy history and offline Demo. Live checks found three Ollama models, rejected an unreachable port and ran Qwen. Chrome verified recovery from a simulated outage, model selection, history and export. The CLI exposes `inferlab check` and `--ollama-port`. The dashboard uses `GET /connection`. Features are adapter declarations. Per-server protocol negotiation belongs in phase 10.

## [ ] 10. OpenAI-compatible servers and vLLM

Accept a base URL and optional credential reference. Support HTTPS, authentication, timeouts, model discovery, streamed chat completions and SSE parsing. Preserve model IDs. Handle missing usage and timing data explicitly. Never write credentials to results, logs or exports.

**Check** — Connect to both Ollama’s compatible API and a real vLLM deployment. Select a served model, run a benchmark, cancel a stream and recover from invalid credentials.

## [ ] 11. Distribution and onboarding

Publish verified release binaries and checksums for macOS Apple Silicon, Linux x86-64 and Windows. Launch the dashboard, offer local detection, saved connections, troubleshooting and a quick preset. Keep manual configuration optional.

**Check** — Time a first run on a clean machine with a running engine. Reach results without Git, Cargo or a configuration file.

## [ ] 12. Experiments and comparisons

Name and save workloads, choose multiple targets and compare against a baseline. Record model revision, precision, tokenizer, template, hardware and runtime settings when known. Flag differences and unknowns. Distinguish controlled engine tests from deployment comparisons.

**Check** — Run the same workload on Ollama and vLLM, inspect relative differences and export CSV and JSON with reproducible settings.

## [ ] 13. Workload generation

Add presets for concurrency, context and output-length sweeps, datasets, request rates and sustained tests. Show duration estimates, failure rates, latency distributions and saturation points.

**Check** — Reproduce a saved sweep, verify offered versus achieved load, and retain useful diagnostics for partial failures.

## [ ] 14. Hardware and inference profiling

Offer optional Apple Silicon, NVIDIA and vLLM telemetry. Align resource, cache and queue timelines with requests. Distinguish the client machine from the inference host.

**Check** — Correlate a slowdown with available counters. Complete a normal run when telemetry is missing or inaccessible.

## [ ] 15. Reporting and automation

Add portable HTML reports, experiment import and export, regression thresholds and CI exit codes. Preview sensitive content before sharing and offer redaction.

**Check** — Reopen an exported experiment, reproduce its workload and demonstrate both passing and failing regression checks in CI.
