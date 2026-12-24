# InferLab

## Rust migration

Follow the [eight-phase migration guide](docs/rust-migration.md). Phase 1 defines the shared data types. The CLI, server and runtime crates are scaffolds. Use stable Rust with Cargo 1.85+ and run `cargo test --workspace --locked` from this directory.

## Python reference

The following instructions apply to the local Python reference. For a fresh checkout, see [reference and recovery](docs/rust-migration.md#reference-and-recovery).

Use Python 3.9+ and a current browser. No pip dependencies.

1. Extract the folder somewhere writable. Open Terminal in the folder.
2. For real runs, install and open [Ollama](https://ollama.com/download). Demo works without it.
3. Run `python3 app.py`. If the browser does not open, visit http://127.0.0.1:8765 in your browser.
4. Leave the default qwen2.5:0.5b tag and click Run benchmark. The first run downloads missing weights through Ollama. Keep the tab open. Stop the server with Ctrl+C when finished.
5. Try qwen2.5:1.5b with the same prompt and settings. Compare the history rows, inspect actual output lengths and open either run to restore its configuration. JSON exports include the prompt and full outputs.

## Reading the results

One warm-up uses a separate greeting prompt. Measured requests repeat your prompt sequentially with temperature 0 and seed 42. Prompt caching can make later requests faster. Use this as a quick warm benchmark. It does not measure quality, cold starts or concurrent capacity.

- First visible text measures elapsed client time until the first nonempty response chunk. It includes any hidden reasoning and may cover several tokens.
- Total latency runs through the final streamed event. Both dashboard times are medians.
- Throughput divides summed Ollama output token counts by summed end-to-end request seconds. It includes prompt processing. Token counts can differ across tokenizers. The token cap is a maximum.
- JSON includes nearest-rank p95 latency. With five samples this is the maximum. Use more requests for serious comparisons.
- Demo generates illustrative numbers independent of your prompt and hardware.

## Local files and troubleshooting

The latest 30 results appear in history. All completed runs remain in runs/ as plaintext JSON including prompts and responses. Delete unwanted files there and refresh. Keep this folder private. Use on a trusted single-user computer.

The app expects Ollama at 127.0.0.1 port 11434. If offline, launch Ollama and refresh. Use local library tags like qwen2.5:0.5b. Namespaced, cloud and remote endpoints are outside this MVP. If a model produces no visible text, try a non-reasoning model or increase the cap. A failed run does not create a completed result.

Run `python3 -m unittest` for offline tests of the HTTP workflow and simulated Ollama API.
