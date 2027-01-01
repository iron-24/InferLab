# InferLab roadmap · Multi-engine benchmarking

Ease of use comes first. Aim for a first successful benchmark within two minutes when a server is already running. A new user should be able to download, connect, select a model and run a preset without editing a file. Keep Demo available offline, avoid surprising downloads and put advanced settings behind useful defaults.

Update the relevant milestone after each verified change. Mark a phase complete only when its acceptance check passes. The earlier [Rust migration](../docs/rust-migration.md) covers phases 1–8.

Phases 1–10 and 12–16 are implemented. Phase 16 passed local checks. Hosted CI verification awaits a GitHub run. GPU worker integration (15A and 15B) remains deferred. Distribution moves to Phase 17. Modal remains on hold and is not a prerequisite.

## [x] 9. Runtime abstraction and connections

Let users check a connection, see available models and understand supported features before benchmarking. Separate connection settings from workloads. Route Demo and native Ollama through a common interface. Move tag rules out of core, preserve provider-specific IDs and keep existing commands working.

**Check** — Run a fake adapter with a namespaced model through the unchanged scheduler. Verify discovery, connection failures, offline Demo, native Ollama and legacy history. Keep remote credentials and HTTP compatibility work in phase 10.

**Verified** — 27 Rust tests passed, including an external test adapter using a namespaced ID, native tag validation, model filtering, legacy history and offline Demo. Live checks found three Ollama models, rejected an unreachable port and ran Qwen. Chrome verified recovery from a simulated outage, model selection, history and export. The CLI exposes `inferlab check` and `--ollama-port`. The dashboard uses `GET /connection`. Features are adapter declarations. Per-server protocol negotiation belongs in phase 10.

## [x] 10. OpenAI-compatible servers and vLLM

Accept a base URL and optional credential reference. Support HTTPS, authentication, timeouts, model discovery, streamed chat completions and SSE parsing. Preserve model IDs. Handle missing usage and timing data explicitly. Never write credentials to results, logs or exports.

**Check** — Connect to both Ollama’s compatible API and a real vLLM deployment. Select a served model, run a benchmark, cancel a stream and recover from invalid credentials.

**Verified** — Native Ollama’s compatible endpoint served local Qwen through the CLI and dashboard, including concurrent requests, cancellation, history and export. A loopback vLLM-style fixture covered a namespaced ID, rejected and corrected credentials, fragmented SSE, trailing usage, missing counts and interrupted generation. Live Apple M4 verification used vLLM 0.36.0 and vLLM Metal 0.36.0.post1 with mlx-community/Qwen2.5-0.5B-Instruct-4bit. Discovery, sequential and concurrent requests, token accounting, streaming cancellation and recovery from invalid credentials passed. See the [Apple Silicon walkthrough](../docs/guide.md#start-vllm-locally-on-apple-silicon).

## [x] 12. Experiments and comparisons

Name and save workloads, choose multiple targets and compare against a baseline. Record model revision, precision, tokenizer, template, hardware and runtime settings when known. Flag differences and unknowns. Distinguish controlled engine tests from deployment comparisons.

**Check** — Run the same workload on Ollama and vLLM, inspect relative differences and export CSV and JSON with reproducible settings.

**Verified** — The [dashboard comparison](../docs/guide.md#compare-engines-with-a-saved-workload) restored a named workload after reload and ran the same two-request prompt on Ollama `qwen2.5:0.5b` and vLLM `mlx-community/Qwen2.5-0.5B-Instruct-4bit`. Switching baselines recalculated percentages without rerunning. CSV and JSON matched the run IDs and measurements. Model differences and unknown settings triggered the deployment comparison label. Chrome also verified cancellation, Demo history restoration and narrow layouts. All 30 Rust tests in the Phase 12 snapshot and three JavaScript tests passed, along with formatting and Clippy. Run the comparison unit tests with `node --test tests/experiments.test.cjs`.

## [x] 13. Workload generation

Add presets for concurrency, context and output-length sweeps, datasets, request rates and sustained tests. Show duration estimates, failure rates, latency distributions and saturation points.

**Check** — Reproduce a saved sweep, verify offered versus achieved load, and retain useful diagnostics for partial failures.

**Verified** — The [workload generator](../docs/guide.md#generate-a-workload) saved and restored a 1, 2, 4 concurrency sweep and ran it on local Ollama with `qwen2.5:0.5b`. At one slot, all six requests completed at 2 requests/s. At 50 offered requests/s, four of six arrivals were dropped. A short sustained test held 1 request/s. Local vLLM ran context length and output cap sweeps with `mlx-community/Qwen2.5-0.5B-Instruct-4bit`. These short tests verify scheduling and reporting only.

Chrome verified dataset history restoration in Demo, cancellation with completed steps retained, JSON export, narrow layouts and the Phase 12 comparison flow. Deterministic Rust tests covered pacing, overload and partial dataset failure with saved diagnostics. Formatting, Clippy, 34 Rust tests and eight JavaScript tests passed in the local workspace. Run the dashboard logic tests with `node --test tests/*.test.cjs`.

## [x] 14. Hardware and inference profiling

Offer optional Apple Silicon, NVIDIA and vLLM telemetry. Align resource, cache and queue timelines with requests. Distinguish the client machine from the inference host.

**Check** — Correlate a slowdown with available counters. Complete a normal run when telemetry is missing or inaccessible.

**Verified** — [Optional profiling](../docs/guide.md#profile-hardware-and-inference) works from the CLI, dashboard, comparisons and generated workloads. On an Apple Silicon Mac, a live vLLM sweep with eight requests per step showed P95 rising from 326 ms at concurrency 1 to 532 ms at concurrency 4. The server queue peaked at zero and two waiting requests respectively. These are observations from one run. The client and server counters have separate labels.

After switching to direct macOS counter reads, three runs per condition with six requests each showed median measured windows 1.1% shorter for Ollama and 0.1% shorter for vLLM with profiling on. Treat those small differences as run-to-run variation. The measurement excludes setup and final reads. A compatible endpoint without vLLM metrics still produced a saved benchmark. A fixture verified access denial and credential isolation. The local workspace passed 40 Rust tests, eight JavaScript tests, formatting and Clippy. Chrome verified history, timeline selection, cancellation and exports.

**Coverage** — NVIDIA parsing and energy integration have fixture coverage only. Verify on an NVIDIA machine when available. Apple Silicon profiling uses unprivileged counters and omits power and temperature.

## [x] 15. Reporting and automation (verified locally)

Add portable HTML reports, experiment import and export, regression thresholds and CI exit codes. Preview sensitive content before sharing and offer redaction.

**Check** — Reopen an exported experiment, reproduce its workload and demonstrate both passing and failing regression checks in CI.

**Verified locally** — The [reporting guide](../docs/guide.md#share-a-report-or-repeat-an-experiment) covers offline HTML, private JSON, comparison CSV, previews and redaction. Chrome reopened a dataset sweep, reproduced its configuration, checked a simulated report offline and tested comparison export and import using local Ollama through both native and compatible endpoints. Restoring never runs an imported endpoint. The [regression command](../docs/guide.md#check-for-regressions-in-ci) passed equal Demo runs and rejected a fixture with 25% higher latency and 20% lower throughput. Invalid input returned code 2. Local checks passed 42 Rust tests, 12 JavaScript tests, formatting and Clippy.

**Pending** — Confirm the [GitHub Actions workflow](../.github/workflows/regression.yml) on a pull request or manual dispatch after pushing. It runs the tested pass, fail and invalid-input cases offline. No worker provisioning is involved.

## [ ] 15A. Attach an existing GPU worker (deferred)

Let each experiment target a named inference worker independently. In **Add connection**, offer Local, Docker, Modal and custom endpoints. Ask for the API base URL and optional credential reference. Detect models, check streaming and show which machine will receive the prompt before starting. Reuse Phase 10 for compatible endpoints.

- **Docker** — Connect to the host port published by an inference container. Provide a loopback example for a local GPU host and an SSH tunnel example for another person's authorized machine. Keep the Docker control socket private.
- **Modal** — Attach an existing deployed inference endpoint. Support Modal proxy authentication separately from model server keys. Record a worker ID only when the deployment provides one. Label load-balanced endpoints explicitly.
- Save connection names and secret references locally. Capture engine, model revision, GPU type, quantization and worker identity when available. Label unknown metadata and distinguish server telemetry from client latency.

**Check** — Select one Docker-hosted worker and one Modal endpoint, benchmark the same workload, reconnect after a restart and export both results without credentials. Show a recovery action for unreachable endpoints, expired access and missing models.

## [ ] 15B. Launch an individual Modal GPU worker (deferred)

Let the user choose a model, GPU type, region where supported, concurrency and idle timeout. Show a cost estimate, a spending limit and a confirmation before any billable launch. Track startup, readiness, warm-up and measured time separately. Associate the deployment with the experiment, support cancellation and clean up resources InferLab created. Keep externally managed endpoints under their owner's control.

**Check** — Launch one worker, wait for readiness, run a benchmark and verify shutdown. Test failure, cancellation and retry without duplicate workers or continued billing. Show the user any cleanup still required.

## [x] 16. Plug-and-play connections

Start with a running inference server. Discover local Ollama and compatible APIs, accept named endpoints, detect vLLM when possible and list exact served models. Test connectivity, streaming and optional server telemetry, with recovery instructions for each failure. Protect credentials using the operating system credential store where available. Keep session-only access and offline Demo easy to use.

**Check** — From an empty profile connect, select a served model and benchmark within two minutes. Verify rejected credentials, recovery, saved connections, missing metrics and a real local model. Repeat against a remote vLLM deployment on a B100 when one is available. No worker provisioning required.

**Verified locally** — Chrome with a fresh profile reached results within two minutes using a protected vLLM fixture. Checks covered rejected credentials, recovery, discovery without generation, optional streaming, session-only reconnect after reload, forgetting a connection, narrow screens and Demo history. A real Ollama compatible endpoint serving `qwen2.5:0.5b` completed the [quick start](../README.md) without server metrics and all 12 measured requests in the 1, 2, 4 sweep. All 44 Rust and 12 JavaScript tests passed, along with formatting and Clippy. Credential storage was tested with a mock. Native store integration and remote B100 verification remain outstanding.

## [ ] 17. Open-source distribution

Choose an open-source license, review tracked examples and history for sensitive data, add contribution and security guidance, and check dependencies. Prepare downloadable packages, signatures, notarization and release checks. Publication remains on hold. The existing Mac build is an early prototype.

Publish verified release binaries and checksums for macOS Apple Silicon, Linux x86-64 and Windows. Launch the dashboard, offer local detection, saved connections, troubleshooting and a quick preset. Keep manual configuration optional.

**Check** — Time a first run on a clean machine with a running engine. Reach results without Git, Cargo or a configuration file.

- [x] Launch the browser automatically and switch to a free loopback port if needed. Support headless startup with `serve --no-open`.
- [x] Discover local engines, offer offline Demo, remember compatible addresses in the browser and run a three-request preset.
- [x] Package the Apple Silicon ZIP and SHA-256 file. Add a native build and smoke-test workflow for all three targets.
- [ ] Restore download instructions in the README and test the final build on a separate machine. Record elapsed time from launch to real results, aiming for under two minutes.
- [ ] Review and reactivate the disabled release workflow. Rebuild and verify all three platforms and checksums against the final code before publishing.

**Local verification** — 31 Rust tests, formatting and Clippy passed. The extracted Mac archive ran with an isolated home, fresh Chrome profile and no Git or Cargo on PATH. With Ollama already serving Qwen 0.5B, automated launch through three results took 2.46 seconds, excluding download and extraction. The test intercepted the browser launch URL and opened it in Chrome. It also verified port 8000 model detection, saved connection removal, port fallback, simulated offline startup, history restoration, chart layout and JSON export. This machine has developer tools installed. The ZIP lacks publisher signing and notarization.

## [ ] 18. Remote GPU telemetry

Support authorized DCGM Exporter and Prometheus endpoints, independent metrics authentication and an optional read-only host collector. Identify host, device and scope explicitly. Keep inference-only connections functional.

**Check** — Profile a remote workload, verify the GPU identity and timestamps against host counters, then disconnect telemetry and finish a benchmark.

## [ ] 19. Production-scale benchmarking

Add longer runs, higher configurable load with safety limits, tokenizer-aware context lengths, JSONL workloads, bursts, Poisson arrivals and traffic replay. Measure inter-token latency, time per output token, goodput, tail latency and uncertainty across repeated trials.

**Check** — Reproduce a seeded workload, verify offered versus achieved rates and demonstrate saturation without losing partial results.

## [ ] 20. Experiment management

Group runs into persistent projects with tags, notes, search, filters, saved dashboards, cross-run baselines and replayable experiment settings.

**Check** — After restart, find an experiment by model and tag, reproduce its workload and compare against the saved baseline.

## [ ] 21. Cost and efficiency analysis

Use explicit prices, device counts and measured energy where available. Estimate cost per million input and output tokens, cost per successful request, tokens per joule, tokens per GPU-second and projected spend. Show assumptions and gaps.

**Check** — Validate a known-price fixture, verify units and avoid cost or efficiency claims where required data is missing.
