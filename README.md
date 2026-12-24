# InferLab

Measure how quickly a local Ollama model responds. Run a benchmark in the terminal or use the Python dashboard to customize the workload and inspect saved results.

## Get started

Install [Git](https://git-scm.com/downloads), then clone the repository. If you already have a checkout, open a terminal in its root directory.

```sh
git clone https://github.com/iron-24/InferLab.git
cd InferLab
```

For real inference, install and open [Ollama](https://ollama.com/download). Run `ollama list` to see which models are installed. Use an exact local library tag from the list in place of `qwen2.5:0.5b` below. If you need a model, download one with `ollama pull qwen2.5:0.5b`.

## Benchmark in the terminal

Install [stable Rust and Cargo](https://rustup.rs/). From the repository root, run either command. Cargo downloads dependencies and compiles the example on first use.

**Installed model** (no automatic model downloads)

```sh
cargo run --locked -p inferlab-runtimes --example benchmark -- qwen2.5:0.5b
```

**Simulated measurements** (no Ollama required)

```sh
cargo run --locked -p inferlab-runtimes --example benchmark -- demo
```

The real benchmark excludes one greeting warm-up, then asks the model to explain GPU matrix multiplication five times with a 64-token cap. It prints median first-visible and total times, p95 latency and end-to-end output throughput. Replace the tag to compare a second model under the same settings.

Each completed benchmark saves a JSON file under `runs/` in the current directory. The printed path identifies the file. It contains the prompt and full responses in plaintext. Demo produces synthetic results independent of your hardware.

## Stream one answer in the terminal

To inspect generated text without saving a benchmark, run this command.

```sh
cargo run --locked -p inferlab-runtimes --example ollama -- qwen2.5:0.5b
```

InferLab asks the model to explain Rust ownership in one sentence, with a 64-token cap. It prints the answer as it arrives, followed by time to first visible text, total time in milliseconds and output token count.

This command uses installed weights only and saves no history. The first request may include model loading time.

## Run repeated benchmarks in the browser

Use Python 3.9+ and a current browser. No pip packages are required. The dashboard uses two Python files from the earlier release in Git history. **On a fresh full clone only**, restore them once. Skip this step if you already have local copies, since restoring overwrites them.

```sh
git restore --source=88377e8 --worktree -- app.py test_app.py
```

Start the dashboard with `python3 app.py`. If the browser does not open automatically, visit [the local dashboard](http://127.0.0.1:8765).

1. Choose **Ollama · Local** and enter a model tag, or choose **Demo** for simulated results. The dashboard downloads missing models automatically.
2. Set the prompt, request count and maximum output tokens. Click **Run benchmark** and keep the tab open.
3. Inspect the latency bars and request details. To compare models, repeat the same settings with a different tag. Click **Open** in history to restore a run or **JSON** to export it.
4. Press Ctrl+C in the terminal to stop the server.

The dashboard shows the latest 30 runs. Completed runs and exports contain full prompts and responses in plaintext. Keep `runs/` private and remove unwanted JSON files before refreshing.

## Read the benchmark metrics

One greeting warms up the model. Measured requests repeat your prompt sequentially at temperature 0 and seed 42. Prompt caching can speed up later requests.

- **First visible text** measures time to the first nonempty response chunk, including any preceding hidden reasoning.
- **Full response** measures time through the final event. Both displayed times are medians.
- **Throughput** divides total output tokens by total request seconds, including prompt processing. Check actual output lengths when comparing models.
- **P95 latency** in the JSON export uses nearest rank. At the default five requests, it equals the slowest request.

## Troubleshooting

- **Connection failed** — Open Ollama or run `ollama serve` in a separate terminal. InferLab connects to `127.0.0.1:11434`.
- **Model unavailable** — Check `ollama list`. Use a local library tag without a namespace or cloud suffix.
- **No visible output** — Try a non-reasoning model or increase the dashboard token cap.
- **Xcode license error on macOS** — If standalone Command Line Tools are installed, run `export DEVELOPER_DIR=/Library/Developer/CommandLineTools` in the same terminal and retry.
