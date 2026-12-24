# InferLab Rust migration

Goal: run the same experiment through a CLI or the existing browser UI and get the same measurements. Keep timing and aggregation in one engine. Work through these milestones in order and check each box after verifying its exit criteria.

## [x] 1. Workspace and data contracts

Create four Cargo packages. Core owns configuration, request samples, summaries, saved runs and progress. Runtimes translate provider events. The server exposes the browser API. The CLI starts the server or invokes the engine directly. Keep core independent of the other packages.

Run `cargo test --workspace`, `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`. Check invalid inputs and round-trip a synthetic Python-format run through Rust. Leave execution for later phases.

## [x] 2. Ollama client

Implement model discovery, local tag checks, missing-model pulls and streamed generation in inferlab-runtimes. Use the local Ollama endpoint. Decode newline-delimited JSON across arbitrary network chunks. Report the first nonempty visible response separately from the final event.

Verify against a fake server with split chunks, pull progress, errors, missing completion and empty output. No model download should be required for tests.

Verified with `cargo test --workspace --locked --offline` after dependencies were fetched. Four runtime tests cover one-byte HTTP chunks, UTF-8, progress, remote model rejection and failure paths. A live request to the installed qwen2.5:0.5b also completed. Real downloads were simulated in tests.

To repeat the live check, start Ollama, run `ollama list`, then run `cargo run --locked -p inferlab-runtimes --example ollama -- qwen2.5:0.5b`. Substitute another installed local library tag if needed. Expect streamed text, first-visible and total milliseconds, and an output token count. The example disables pulls and writes no history. Phase 3 should use an empty output callback for timed samples to avoid measuring console writes.

## [x] 3. Benchmark engine and metrics

Port Demo and sequential execution. Exclude one greeting warm-up, then repeat the prompt with seed 42 and temperature 0. Measure with a monotonic clock. Save completed runs atomically. Keep failed runs out of history.

Check fixed samples by hand. Use median first-visible and total milliseconds, nearest-rank p95 latency and total output tokens divided by summed request seconds. Test odd and even sample counts and a failed stream.

Verified with 12 workspace tests, including invalid inputs, nearest rank at 20 requests, greeting exclusion, deterministic Demo persistence and interruption during the second measured response. The live qwen2.5:0.5b run produced five rows. Independent calculations from the JSON matched all four summary metrics.

Repeat with `cargo run --locked -p inferlab-runtimes --example benchmark -- qwen2.5:0.5b` or substitute `demo`. The example uses installed models only. The CLI can reuse `inferlab_runtimes::benchmark` with a validated config, history directory and progress callback.

## [x] 4. CLI

Implement `inferlab bench` with runtime, model, prompt, request count and token cap. Send progress to stderr and machine-readable results to stdout. Use the shared configuration validator.

Verify Demo works offline, JSON parses, and invalid flags or failed requests return nonzero exit codes.

Verified with 15 workspace tests and a two-request local Qwen run. The CLI displays a terminal summary and emits the full JSON record when redirected or given `--json`. Progress and optional `--verbose` previews use stderr. A bounded queue isolates terminal writes from generation. Tests cover omitted warm-up text, chunk order, JSON separation and validation. A missing local tag returned nonzero with empty stdout and no new history file.

## [x] 5. HTTP server and dashboard

Add `inferlab serve` with Axum on 127.0.0.1:8765. Serve index.html and preserve GET /models, GET /history and POST /run with newline-delimited progress and result events. Keep host and origin checks, request size limits and single-run exclusion.

Run Demo in a browser, inspect the chart, reopen a history row, verify restored settings and export JSON. Test overlapping runs and invalid origins.

Verified with 19 Rust tests and 3 Python reference tests. HTTP tests cover streamed Demo events, history, invalid hosts and origins, request size and content type, and busy-slot rejection and recovery. In a temporary directory, Chrome displayed the Demo chart, restored the saved settings after reload and exported JSON. An installed qwen2.5:0.5b also completed a dashboard run.

Repeat with `inferlab serve` at http://127.0.0.1:8765. The HTML is embedded at build time. Rebuild after editing index.html. Use separate working directories for parity tests and stop one server before starting the other.

## [x] 6. Behavioral parity

Use synthetic prompts, a fake Ollama service and isolated run directories for both implementations. Compare defaults, validation, event order, errors, summaries and history. Normalize IDs, timestamps and host values. Use fixed timing inputs for exact metric comparisons.

Require passing contract tests and successful reads of older Demo and Ollama JSON. Smoke-test a local model when available and record any skipped checks. Never commit personal prompts or outputs.

Verified identical dashboard HTML, exact four- and five-sample Demo results, simulated pull and generation requests, progress order, 13 error cases, and loading Python Demo and Ollama history. Fixed repeated Rust pull progress notifications. Both engines passed the live smoke check. Timing summaries are independently recalculated per run. Error wording, host strings, IDs, timestamps and live response times need not match. This check covers the shared workflows, not every malformed input or runtime failure.

## [x] 7. Retire Python

Rust is the sole supported implementation. The CLI, embedded dashboard and workspace tests run without Python. The previous Python implementation remains available in Git at commit 88377e8.

For release verification, build a clean checkout with `cargo build --locked -p inferlab-cli`, run `cargo test --workspace --locked`, then use `inferlab serve` to run Demo, reopen history and export JSON.

## [x] 8. Advanced metrics and concurrency

Add separate load, prefill and decode timings where available. Distinguish decode speed from end-to-end throughput. Introduce controlled concurrency, cancellation, unique prompts and warm/cold workload labels. Version future schema changes and retain a legacy reader.

Verify concurrency limits with a fake runtime, measure throughput over wall time for overlapping requests, and test cancellation and partial failures. Compare one-worker results with the sequential baseline.

Implemented bounded request scheduling, cancellation in both interfaces, numbered prompts and optional warm-up. Cold means no greeting and does not force model eviction. Schema v2 records provider timings, aggregate stage rates and the measured window. Legacy runs retain their sequential defaults.

Verified 23 Rust tests, formatting and Clippy. Fake requests exercised the concurrency bound, out-of-order completion, cancellation, failure after partial completion and one-worker compatibility. Chrome verified Demo chart rendering, restored workload settings, export, cancellation and a live four-request Qwen run at concurrency two. Recomputed throughput using elapsed time. A separate Ctrl+C check exited without publishing a partial result.

To repeat the comparison, follow **Compare concurrency levels** and **Ollama timing breakdown** in the README. Restart any existing server after reinstalling because the dashboard is embedded in the binary.
