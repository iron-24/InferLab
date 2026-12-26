# InferLab

Measure how quickly a local Ollama model responds. Customize a benchmark in the terminal or use the browser dashboard to explore saved results.

## Get started

Install [Git](https://git-scm.com/downloads), then clone the repository. If you already have a checkout, open a terminal in its root directory.

```sh
git clone https://github.com/iron-24/InferLab.git
cd InferLab
```

For real inference, install and open [Ollama](https://ollama.com/download). Run `ollama list` to see which models are installed. Use an exact local library tag from the list in place of `qwen2.5:0.5b` below. If you need a model, download one with `ollama pull qwen2.5:0.5b`.

## Check your connection

With InferLab installed, run `inferlab check`. It lists usable local models and the features supported by the adapter. It does not generate text, load weights or download models. An empty list means the server answered but no supported local model was found. To test without Ollama, use `inferlab check --runtime demo`.

From a source checkout, use `cargo run --locked -p inferlab-cli -- check`. For scripts, use `inferlab check --json`. Failed checks exit nonzero and report the problem on stderr.

By default InferLab connects to native Ollama at 127.0.0.1:11434. If yours listens on a different local port, pass the same port to each command. These examples use port 11500.

```sh
inferlab check --ollama-port 11500
inferlab bench --ollama-port 11500 --model qwen2.5:0.5b
inferlab serve --ollama-port 11500
```

This changes the Ollama connection only. The dashboard still opens at port 8765. The adapter reports supported features; individual models may omit timing fields.

## Run the CLI

Install [stable Rust and Cargo](https://rustup.rs/). From the repository root, build the CLI and try a simulated run. Demo needs no Ollama installation and produces synthetic measurements.

```sh
cargo build --locked -p inferlab-cli
./target/debug/inferlab bench --runtime demo
```

For a real benchmark, start Ollama and use an installed tag. The CLI never downloads model weights. This example runs one excluded greeting and five measured requests.

```sh
./target/debug/inferlab bench --model qwen2.5:0.5b \
  --prompt "Explain matrix multiplication in one sentence." \
  --requests 5 --max-tokens 64
```

To install the command on your Cargo path, run `cargo install --locked --path crates/inferlab-cli`. You can then use `inferlab bench` from any directory. Run `inferlab bench --help` to see all options.

| Option | Default | Purpose |
| --- | --- | --- |
| `--runtime` | `ollama` | Choose `ollama` or `demo`. |
| `--model` | `qwen2.5:0.5b` | Select an installed local tag. Demo ignores this option. |
| `--prompt` | GPU matrix multiplication question | Repeat the same prompt, up to 4,000 characters. |
| `--requests` | 5 | Measure 1–50 requests in total. |
| `--concurrency` | 1 | Maximum requests in flight, from 1 to the request count. |
| `--cold` | Off | Skip the excluded greeting. Does not unload a resident model. |
| `--unique-prompts` | Off | Prefix each prompt with its request number. |
| `--max-tokens` | 64 | Cap each response at 8–512 tokens. |
| `-v`, `--verbose` | Off | Preview measured responses live on stderr. |
| `--json` | Automatic when piped or redirected | Print the full JSON record even in a terminal. |

### Compare concurrency levels

Keep the total request count, model, prompt and token cap fixed. In a shell such as zsh or bash, run the following after installing the CLI.

```sh
for workers in 1 2 4; do
  inferlab bench --model qwen2.5:0.5b --requests 20 --max-tokens 64 \
    --concurrency "$workers" --unique-prompts
done
```

Each run sends 20 requests in total. When one finishes, the next starts until the workload is exhausted. Ollama may queue work internally. Compare throughput alongside first-visible and p95 latency to see the cost of extra concurrency. Start small to avoid memory pressure.

For a single request without a warm-up, run `inferlab bench --cold --requests 1`. A cold label only means InferLab skipped the greeting. Check the reported load time because weights may still be resident. Unique prompts use prefixes such as `[Request 1]` and repeat across runs. They change the input and do not guarantee an empty cache.

Press Ctrl+C during a CLI run or click **Cancel benchmark** in the dashboard to stop. Failed or cancelled workloads do not save partial results. Ollama may take time to release pending work.

### Watch responses while keeping results separate

```sh
./target/debug/inferlab bench --model qwen2.5:0.5b --requests 2 --verbose
```

Progress and indented preview text go to stderr. The warm-up response stays hidden. With concurrency above one, only the first response streams to avoid interleaving. The terminal ends with a separate summary of median first text, median latency, p95 latency and throughput. A slow terminal may skip preview chunks with a warning. Saved responses remain complete. For timing comparisons, leave verbose mode off to minimize display overhead.

To watch the preview while saving machine-readable output, redirect stdout only.

```sh
./target/debug/inferlab bench --model qwen2.5:0.5b --verbose > result.json
```

The redirected file contains one JSON object including the configuration, per-request responses and metrics. Invalid arguments and failed requests return a nonzero exit code with diagnostics on stderr. Each successful run also writes `runs/<id>.json` under the current directory. Keep these files private because they contain plaintext prompts and responses.

## Stream one answer in the terminal

To inspect generated text without saving a benchmark, run this command.

```sh
cargo run --locked -p inferlab-runtimes --example ollama -- qwen2.5:0.5b
```

InferLab asks the model to explain Rust ownership in one sentence, with a 64-token cap. It prints the answer as it arrives, followed by time to first visible text, total time in milliseconds and output token count.

This command uses installed weights only and saves no history. The first request may include model loading time.

## Run the HTTP server and dashboard

The Rust executable includes the dashboard. You only need a current browser and the CLI. If you already installed InferLab, start the server from the directory whose `runs/` history you want to see.

```sh
inferlab serve
```

To build and start directly from a checkout with [stable Rust and Cargo](https://rustup.rs/), use this alternative from the repository root.

```sh
cargo run --locked -p inferlab-cli -- serve
```

Leave the terminal open and visit [http://127.0.0.1:8765](http://127.0.0.1:8765). Use this exact address because the server checks the host and browser origin. The server listens only on this computer. No Python or separate frontend process is required.

1. Choose **Ollama · Local** and select an installed model from the dropdown. Open **Connection details** to inspect the endpoint and capabilities. If Ollama was offline, start it and click **Refresh**. To try a new model, select **Enter a model tag…** and confirm the download when prompted. Choose **Demo** for simulated results.
2. Set the prompt, requests, token cap and **Concurrency**. Choose **Warm** or **Cold** under **Start** and repeated or numbered inputs under **Prompt strategy**. Click **Run benchmark** and keep the tab open.
3. Inspect the latency bars and request details. To compare models, repeat the same settings with a different tag. Click **Open** in history to restore a run or **JSON** to export it.
4. Press Ctrl+C in the terminal to stop the server.

Only one dashboard benchmark can run at a time. CLI and dashboard runs share history when started in the same directory. Refresh the page after a CLI benchmark to see it.

The dashboard shows the latest 30 valid runs by file modification time. Completed runs and exports contain full prompts and responses in plaintext. Keep `runs/` private and remove unwanted JSON files before refreshing.

## Read the benchmark metrics

Warm runs exclude one greeting. Measured requests use temperature 0 and seed 42. Prompt caching can speed up later requests.

- **First visible text** measures time to the first nonempty response chunk, including any preceding hidden reasoning.
- **Full response** measures time through the final event. Both displayed times are medians.
- **Throughput** divides total output tokens by the measured window in seconds, including prompt processing. With one worker the window is summed request latency. With multiple workers it is elapsed wall time from dispatch to completion, so overlapping time counts once. Demo simulates scheduling using synthetic durations. Check actual output lengths when comparing models.
- **P95 latency** in the JSON export uses nearest rank. At the default five requests, it equals the slowest request.

### Ollama timing breakdown

The CLI summary and dashboard show these metrics when Ollama reports the required fields. Expand **Request details** to see individual timings.

| Metric | Meaning |
| --- | --- |
| Load | Median time Ollama reports for loading the model, in ms. |
| Prefill | Median time processing input tokens, in ms. |
| Decode | Median time generating output tokens, in ms. |
| Prefill speed | Total processed input tokens divided by summed prefill seconds. |
| Decode speed | Total generated tokens divided by summed decode seconds. This measures generation speed per active request, while throughput measures the whole workload. |

JSON records use `schema_version: 2`. Look for `wall_ms`, `median_load_ms`, `median_prefill_ms`, `median_decode_ms`, `prefill_tps` and `decode_tps`. Rows follow submission order and include `request_prompt` for numbered inputs. Missing provider timings or undefined rates are omitted. Older records open with warm, repeated, single-worker defaults.

## Troubleshooting

- **Unknown serve command** — Reinstall from the checkout with `cargo install --locked --path crates/inferlab-cli`.
- **Address already in use** — Stop the server using port 8765 before starting another one.

- **Connection failed** — Open Ollama or run `ollama serve` in a separate terminal. InferLab connects to `127.0.0.1:11434`.
- **Model unavailable** — Check `ollama list`. Use a local library tag without a namespace or cloud suffix.
- **No visible output** — Try a non-reasoning model or increase the dashboard token cap.
- **Xcode license error on macOS** — If standalone Command Line Tools are installed, run `export DEVELOPER_DIR=/Library/Developer/CommandLineTools` in the same terminal and retry.
