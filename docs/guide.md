# InferLab guide

[Quick start](../README.md) · [Workloads](#generate-a-workload) · [Comparisons](#compare-engines-with-a-saved-workload) · [CLI](#run-the-cli) · [Troubleshooting](#troubleshooting)

Benchmark Ollama, vLLM and other OpenAI-compatible chat servers. Customize a benchmark in the terminal or use the browser dashboard to explore saved results.

## Get started

### Install from source

Install [Git](https://git-scm.com/downloads) and [stable Rust](https://rustup.rs/), then run

```sh
git clone https://github.com/iron-24/InferLab.git
cd InferLab
cargo install --locked --path crates/inferlab-cli
inferlab serve
```

Keep the terminal open and open the printed address in your browser. Choose **Demo · Simulated data** and click **Quick benchmark** to try InferLab without a model. Press Ctrl+C in the terminal to stop.

### Run a real model

Start Ollama with an installed model or a local OpenAI-compatible server such as vLLM, then launch InferLab. It checks Ollama on port 11434 and the compatible API at `http://127.0.0.1:8000/v1`. Choose the connection and model, verify the destination and click **Quick benchmark**. This uses the sample prompt, one warm-up and three sequential requests capped at 64 tokens each. Confirm the model name and three measured requests.

### Add a server

1. Click **+ Add server** and paste the trusted API base address. A bare host such as `localhost:8000` gets `/v1` automatically. For a gateway, include the full prefix, for example `https://gpu.example.org/team/v1`. Use HTTPS or a loopback tunnel for API keys. Never put a secret in the URL or connection name.
2. Enter a key if required. **Test connection** lists served models and checks for public vLLM metrics without sending a prompt. The metrics request carries no key. A missing metrics endpoint only affects server profiling. If discovery is disabled, use the [CLI with an explicit model ID](#connect-to-vllm).
3. Choose the model. **Test streaming** optionally sends one short prompt capped at 16 output tokens. This may incur usage charges. It creates no history entry. If the server rejects `stream_options`, click **Back**, open **Compatibility**, skip token counts and test again. You can measure latency even when throughput is unavailable.
4. Give the server a name and click **Use connection**. Check the destination before starting a benchmark. To change credentials later, choose **Reconnect**.

**Remember this address** saves the name, address and connection preferences for this browser and dashboard port. A session key stays in the local InferLab process. Reloading the tab loses its session handle. Reconnect after a reload or 12 hours of inactivity. Stop the process to clear all sessions.

**Save key in system credential store** opts into macOS Keychain, Windows Credential Manager or Linux Secret Service. Selecting a saved server lets InferLab retrieve its key. If storage is unavailable, use a session key. **Forget connection** removes the browser entry and its associated saved key. Do this before clearing browser data or switching ports. Clearing browser data alone leaves the OS entry intact.

`inferlab serve` saves history in the current folder under `runs/`. The command examples below assume the executable is on your PATH. Otherwise substitute `./inferlab` or `.\inferlab.exe` for `inferlab`.

For an existing server, skip to [Connect to vLLM](#connect-to-vllm). For native Ollama, install and open [Ollama](https://ollama.com/download). Run `ollama list` to see which models are installed. Use an exact local library tag from the list in place of `qwen2.5:0.5b` below. If you need a model, download one with `ollama pull qwen2.5:0.5b`.

## Share a report or repeat an experiment

Start the current dashboard with `cargo run --locked -p inferlab-cli -- serve`. Select **Demo** and click **Quick benchmark** to try this without a model. The same controls work with real runs, comparisons and generated workloads.

| Goal | Dashboard steps |
| --- | --- |
| Share results | Click **Report**, keep **Hide private details** checked, review the preview and click **Download HTML**. Open the standalone file in a browser, even offline. |
| Keep an experiment for replay | Choose **JSON** or **Workload JSON**, review the private file and click **Download JSON**. |
| Reopen a saved experiment | Click **Import JSON**, select a file up to 32 MiB, review the results, then click **Restore workload**. Verify the prompt and destination before running. |
| Analyze comparison data | Choose **CSV** on a comparison, inspect the preview and click **Download CSV**. |

Redacted HTML contains numeric results, workload settings, generic labels and selected profiling peaks. It omits names, prompts, responses, addresses, error messages and raw records. Review the numbers themselves before sharing. Unchecking **Hide private details** embeds the original data in an expandable section. JSON, CSV and private HTML can contain sensitive data.

Use JSON to replay settings. Importing a file never sends a prompt, connects to a server from the file or adds a run to history. Demo files select Demo. For real runs, choose the intended engine and model yourself. Comparison imports restore the workload and list the original models so you can reselect trusted targets and set the baseline. Sweep imports restore all planned steps, including the dataset when present. To reproduce an experiment, review the settings, run again and compare the new results.

## Check for regressions in CI

From the checkout, try the offline check with two simulated runs. The `regress` command reads local single-run JSON files and requires no server.

```sh
cargo build --locked -p inferlab-cli
./target/debug/inferlab bench --runtime demo --json > baseline.json
./target/debug/inferlab bench --runtime demo --json > candidate.json
./target/debug/inferlab regress baseline.json candidate.json \
  --max-latency-pct 10 --max-p95-pct 10 --max-throughput-drop-pct 5 --json
```

For a real check, save a known-good run before changing your setup. Then repeat the same command with the same model, prompt, limits, concurrency, warm-up and profiling choices, writing to a separate candidate file. For example, with Ollama running and the tag installed:

```sh
./target/debug/inferlab bench --model qwen2.5:0.5b --requests 20 --max-tokens 64 --json > baseline.json
# Repeat after the change you want to measure.
./target/debug/inferlab bench --model qwen2.5:0.5b --requests 20 --max-tokens 64 --json > candidate.json
./target/debug/inferlab regress baseline.json candidate.json
```

| Exit | Meaning |
| --- | --- |
| `0` | All checks are within limits. Equality passes. |
| `1` | At least one regression exceeds its limit. |
| `2` | Invalid arguments or unusable inputs, including mismatched settings or a missing required measurement. |

Median and P95 latency each allow a 10% increase by default. Throughput is checked only when you pass `--max-throughput-drop-pct`. Positive regression percentages mean worse performance for both latency and throughput. Omit `--json` for a readable verdict. Each input must be a complete single run up to 32 MiB with matching configuration and model digest. Use individual files from `runs/` for sweep steps. Aggregate comparison and sweep files belong in **Import JSON**.

Keep the underlying hardware and server configuration consistent and repeat noisy measurements before drawing conclusions. The check cannot detect every server-side change. Keep raw benchmark files private and out of version control. The [regression workflow](../.github/workflows/regression.yml) exercises exit codes and deterministic Demo comparisons on pull requests or manual dispatch. It requires no GPU or credentials.

## Profile hardware and inference

Profiling is optional and off by default. Use it to see what else was happening during a slow request. No extra software or administrator access is needed for the Apple Silicon counters. Demo skips profiling.

### Try it with a real model

1. Start Ollama with an installed model or [start vLLM locally](#start-vllm-locally-on-apple-silicon). From the checkout, run `cargo run --locked -p inferlab-cli -- serve` and open the printed URL.
2. In **Configuration**, choose **Ollama · Local** or **Local API · 8000**. Select a model and check **Enable hardware profiling**. Set **Requests** to 8, **Max tokens** to 64 and use a prompt such as `Explain the history of mathematics in detail.`
3. Click **Generate workload**, select **Concurrency sweep**, enter `1, 4` and click **Run workload**. You can also profile a single benchmark or **Compare engines**.
4. Compare P95 latency for both steps. Click **Inspect** on each row and select **Server · waiting requests** for vLLM or **Client · GPU activity** on your Mac. Move the pointer across the chart or use the slider and arrow keys. Violet shows the selected reading. Teal bars show request start and end times in submission order.
5. Look for slow requests overlapping a queue or high GPU activity. Repeat with a lower concurrency or shorter context to test your explanation. Repeat with profiling off to check measurement overhead.

**Run history** restores the profile for each step. **JSON** includes sampled values, request windows, summaries and diagnostic notes under `profile`. Workload and comparison JSON retain profiles for each target. Comparison CSV includes selected peaks and the prefix hit rate.

### Profile from the terminal

Run either command from the repository root. Replace the model tag or URL as needed. For multiple served models add `--model` and the exact served ID.

```sh
cargo run --locked -p inferlab-cli -- bench --profile --model qwen2.5:0.5b \
  --requests 8 --concurrency 2 --max-tokens 64

cargo run --locked -p inferlab-cli -- bench --profile --url http://127.0.0.1:8000/v1 \
  --requests 8 --concurrency 4 --max-tokens 64
```

Add `--json` for the full timeline. The normal terminal summary lists sample means and peaks. A run can finish even when a counter is missing.

### What is measured

| Source | Available readings | Scope |
| --- | --- | --- |
| Apple Silicon | CPU and GPU activity, wired memory and memory occupied by the compressor | The entire Mac running InferLab. Wired and compressor readings describe specific memory categories. |
| vLLM | Running and waiting requests, KV cache utilization, prefix cache hit rate | The selected server, including other traffic. Request counts are summed across engines, KV cache shows the highest utilization, and the hit rate uses changes in hit and query counters over the run. |
| NVIDIA on non-macOS hosts | GPU utilization, GPU memory, board power and temperature when available through `nvidia-smi` | The client computer. For multiple GPUs, utilization and temperature use the maximum, memory and power use the sum. |

**Client** always means the machine running InferLab. If your model runs remotely, client GPU readings cannot tell you the remote GPU load. For a compatible API, InferLab checks `/metrics` beside `/v1` using a separate unauthenticated request with no redirects. A custom path prefix is retained. If access is denied, the endpoint is slow or metrics are absent, the benchmark continues with available readings. No inference credentials are sent to the metrics endpoint.

The sampler brackets the measured requests after warm-up, then takes readings about every 250 ms with a limit of 1,201 points. Boundary readings are taken just outside the measured window. Brief events can be missed. Sample means use only available readings. Queue, KV cache and GPU activity notes indicate correlations, not proof of a bottleneck.

For native Ollama with at least two seconds of complete client GPU power readings, InferLab estimates output tokens per client GPU joule when token counts are available. This includes other GPU activity. Only interpret it for inference on that computer. Apple Silicon power and temperature are unavailable in this mode.

## Generate a workload

Use a sweep to see how one model responds as you change one setting. Start Ollama with an installed model or [start vLLM](#connect-to-vllm). From the repository root, launch the current dashboard and follow the URL in the terminal.

```sh
cargo run --locked -p inferlab-cli -- serve
```

### First real-model test

1. In **Configuration**, choose **Ollama · Local** and an installed model such as `qwen2.5:0.5b`. For a local vLLM server choose **Local API · 8000** and its served model. Check the destination. The generator uses one model at a time and never pulls weights.
2. Enter `Name two prime numbers.`, set **Requests** to 4, **Max tokens** to 16 and **Start** to Warm.
3. Click **Generate workload**. Keep **Concurrency sweep** and `1, 2, 4`. Check the estimate for 12 measured requests plus three warm-ups. Click **Save workload** and name it `Concurrency check`.
4. Click **Run workload**. Expect three rows. Compare **Achieved /s** with **P95 ms**. If more concurrency raises latency with little gain in completions, try the previous level.
5. Click **Workload JSON** to keep the full report. Reload, select **Concurrency check** from **Saved workloads**, verify the current model and click **Run workload** again. To repeat on another engine, change the connection and model. **Run benchmark** runs the ordinary single configuration.

### Choose a test type

| Test | Example | What changes |
| --- | --- | --- |
| Concurrency sweep | `1, 2, 4` | Maximum requests in flight. Set Requests at least as high as the largest value. |
| Context length | `256, 1024, 3072` | Pad the front of the prompt to the specified character length before optional numbering. Token counts vary by tokenizer. Maximum 4,000 characters. |
| Output token cap | `16, 32, 64` | Change the generation ceiling from 8 to 512 tokens. The model can stop early. |
| Request rate | `1, 2, 5` | Offer evenly spaced requests at each rate. Set Requests to 10 and Concurrency to 1 to see which rates a single slot can handle. |
| Sustained load | `1` for 30 seconds | Hold one rate for a fixed window. Rate × seconds determines the number of requests. |
| Prompt dataset | Paste lines or open a plain text file | Each nonempty line replaces the prompt for one request. Blank lines are ignored. Use **Repeat prompt** to avoid numbering. Keep the encoded request under 32 KB. |

Use up to ten comma-separated settings and 1–50 requests per step. Rates are whole numbers from 1 to 50 requests/s. Steps run sequentially. Warm mode sends one excluded greeting per step. Estimates use the last displayed median for the same model and runtime when available, otherwise one second per request. Model loading, server queues and generation length can change the actual time.

### Interpret load results

- **Offered /s** is the requested arrival rate. **Achieved /s** counts successful requests per second across the measured window, including time for outstanding requests to finish. Unpaced tests start another request as soon as a slot opens.
- **Failed** means an attempted request returned an error. **Dropped** means no request was sent because all slots were occupied or the scheduler missed its deadline. **Loss** combines both as a percentage of planned requests.
- **P50**, **P95** and **P99** describe successful response times. With 50 or fewer samples P99 is the maximum. Saturation hints flag drops, achieved rates under 90% of the target, or at most 5% more completions per second alongside rising P95 at higher concurrency. Short runs and client limits can trigger these hints. Repeat before choosing a production setting.
- **Cancel workload** stops the current step and skips remaining steps. Completed steps with successful samples stay in history, including request-level errors. **Open** restores one step. Use **Saved workloads** to restore the full plan. Export the report before reloading or starting another sweep to preserve step errors and the full sequence.

Saved plans include plaintext prompts and dataset lines in browser storage. History and exported JSON can include prompts, responses, endpoints and errors. Use synthetic data when testing and review files before sharing.

## Compare engines with a saved workload

Start Ollama with an installed model and [start vLLM](#connect-to-vllm). From the checkout, run `cargo run --locked -p inferlab-cli -- serve` to use the current dashboard.

1. Set a prompt, request count, token cap, concurrency, warm-up and prompt strategy. Click **Save workload** and give it a name. The **Saved workloads** menu restores these settings independently of your model selection.
2. Click **Compare engines**. Choose **Ollama · Local** and an installed model, then **+ Add target**. Select **Local API · 8000** or use **+ Add server** for a different compatible endpoint. Choose its model and add the second target. Demo is excluded from comparisons.
3. For each target, fill in **Target details** before adding it if you know the revision, precision, tokenizer, template, hardware or runtime settings. Leave unknowns blank. Check both destinations before sending your prompt.
4. Pick a baseline and click **Run comparison**. Each target runs separately with the same current settings. Select a different baseline after completion to recalculate the percentages immediately.
5. Export **CSV** or **JSON** before changing the target list, starting another comparison or reloading. The report includes the prompt, destinations, settings, target details and run IDs. Keep it private. Individual runs remain in **Run history**. Cancelling stops the active run and skips remaining targets.

First text and response times are medians. P95 describes request latency and wall time covers the measured batch. Each change is `100 × (target − baseline) / baseline`. A negative latency change means less waiting. A positive output rate change means higher throughput. A dash indicates missing data or a zero denominator. JSON uses a zero-based baseline index.

**Deployment comparison** flags differences or missing information. Two Qwen builds with different quantization can give different results even on the same machine. To isolate engine effects, match the model artifacts, hardware, tokenizer, template and settings, and repeat in reversed order. **Matched settings** relies on your entries. InferLab includes a model digest when available.

Saved workloads include plaintext prompts in browser storage for the current dashboard address. Use **Delete** to remove a selected workload. Keep secrets out of prompts and target details.

## Connect to vLLM

If your server is already running, substitute its API base URL below. InferLab adds `/v1` for a bare host and preserves custom path prefixes.

```sh
API=http://127.0.0.1:8000/v1
inferlab check --url "$API"
inferlab bench --url "$API" --requests 3 --verbose
inferlab serve --url "$API"
```

In the dashboard, select a served model and click **Run benchmark**. The URL belongs to this server process. Keep the terminal open while using it.

**Model selection.** The CLI selects the only model returned by `GET /models`. For multiple models or servers without discovery, pass the exact ID with `--model`. Chat requests use `POST /chat/completions` with streaming enabled. Your prompt goes to the configured server. Choose a trusted endpoint and use synthetic prompts for testing.

### Start vLLM locally on Apple Silicon

On an Apple Silicon Mac running macOS 15 or newer, install [vLLM Metal](https://github.com/vllm-project/vllm-metal/blob/main/docs/installation.md) once. The following uses the stable installer with an isolated environment. If you already installed it, skip to activation.

```sh
installer=$(mktemp)
curl -fsSL https://raw.githubusercontent.com/vllm-project/vllm-metal/main/install.sh -o "$installer"
VLLM_METAL_VENV="${VLLM_METAL_VENV:-$HOME/.venv-vllm-metal}" bash "$installer" --stable
```

In one terminal, activate the environment and start a small model. The first launch fetches the model weights. Leave this terminal open while benchmarking and press Ctrl+C there to stop vLLM.

```sh
source "${VLLM_METAL_VENV:-$HOME/.venv-vllm-metal}/bin/activate"
vllm serve mlx-community/Qwen2.5-0.5B-Instruct-4bit --host 127.0.0.1 --port 8000 --max-model-len 2048 --max-num-seqs 2
```

Once startup completes, use another terminal. InferLab selects the single model served on port 8000.

```sh
inferlab check --url http://127.0.0.1:8000/v1
inferlab bench --url http://127.0.0.1:8000/v1 --requests 4 --concurrency 2 --max-tokens 48 --verbose
```

### Start vLLM on a Linux GPU server

On a compatible GPU host with [vLLM installed](https://docs.vllm.ai/en/stable/getting_started/installation/), launch an instruction model with a chat template. The first launch may download weights. See [vLLM online serving](https://docs.vllm.ai/en/stable/serving/online_serving/).

```sh
vllm serve Qwen/Qwen2.5-0.5B-Instruct --host 127.0.0.1 --port 8000
```

If the GPU host is remote, open a second terminal on your Mac and keep this tunnel running. Replace `user@gpu-host` with your SSH destination.

```sh
ssh -N -L 8000:127.0.0.1:8000 user@gpu-host
```

In another terminal on the Mac, run the following once vLLM reports it is ready.

```sh
API=http://127.0.0.1:8000/v1
inferlab check --url "$API"
inferlab bench --url "$API" --model Qwen/Qwen2.5-0.5B-Instruct \
  --requests 8 --concurrency 2 --max-tokens 64 --verbose
```

Check that discovery shows the model, text streams during the first measured request and the saved JSON has eight rows. Network time is included. To check cancellation, interrupt a longer run with Ctrl+C.

### Authentication and compatibility

For a protected server, set a local environment variable using your shell or secret manager. Pass its **name** with each command. Use HTTPS for remote credentials or a localhost tunnel. On macOS with zsh:

```sh
read -rs 'VLLM_KEY?API key: '
export VLLM_KEY
inferlab check --url "$API" --api-key-env VLLM_KEY
inferlab bench --url "$API" --api-key-env VLLM_KEY --requests 3
inferlab serve --url "$API" --api-key-env VLLM_KEY
```

- A 401 or 403 means the server rejected access. Update the variable and rerun the command. The browser uses the local Rust server for authentication.
- Set `--timeout 300` to allow five minutes per compatible request. The default is 180 seconds.
- If the server rejects `stream_options`, add `--no-usage`. When any response lacks output counts, throughput is unavailable and JSON records it as null. Latency remains available. Native Ollama stage timings are unavailable through this interface.
- To test the same client locally with Ollama, run `inferlab bench --url http://127.0.0.1:11434/v1 --model qwen2.5:0.5b --requests 3` with that model installed.

## Check your connection

With InferLab installed, run `inferlab check`. It lists usable local models and the features supported by the adapter. It does not generate text, load weights or download models. An empty list means the server answered but no supported local model was found. To test without Ollama, use `inferlab check --runtime demo`.

From a source checkout, use `cargo run --locked -p inferlab-cli -- check`. For scripts, use `inferlab check --json`. Failed checks exit nonzero and report the problem on stderr.

By default InferLab connects to native Ollama at 127.0.0.1:11434. If yours listens on a different local port, pass the same port to each command. These examples use port 11500.

```sh
inferlab check --ollama-port 11500
inferlab bench --ollama-port 11500 --model qwen2.5:0.5b
inferlab serve --ollama-port 11500
```

This changes the Ollama connection only. The dashboard uses port 8765. The adapter reports supported features; individual models may omit timing fields.

## Run the CLI

Try a simulated run from a writable folder. Demo produces synthetic measurements.

```sh
inferlab bench --runtime demo
```

For a real benchmark, start Ollama and use an installed tag. The CLI never downloads model weights. This example runs one excluded greeting and five measured requests.

```sh
inferlab bench --model qwen2.5:0.5b \
  --prompt "Explain matrix multiplication in one sentence." \
  --requests 5 --max-tokens 64
```

Run `inferlab bench --help` to see all options.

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
| `--profile` | Off | Collect available client hardware and server counters with request timelines. |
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

Press Ctrl+C during a CLI run or click **Cancel benchmark** in the dashboard to stop. Ordinary single runs save results only on success. Generated workloads retain completed steps and report individual failures. Ollama may take time to release pending work.

### Watch responses while keeping results separate

```sh
inferlab bench --model qwen2.5:0.5b --requests 2 --verbose
```

Progress and indented preview text go to stderr. The warm-up response stays hidden. With concurrency above one, only the first response streams to avoid interleaving. The terminal ends with a separate summary of median first text, median latency, p95 latency and throughput. A slow terminal may skip preview chunks with a warning. Saved responses remain complete. For timing comparisons, leave verbose mode off to minimize display overhead.

To watch the preview while saving machine-readable output, redirect stdout only.

```sh
inferlab bench --model qwen2.5:0.5b --verbose > result.json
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

Leave the terminal open. Open the printed URL in your browser at [http://127.0.0.1:8765](http://127.0.0.1:8765). Use this exact address because the server checks the host and browser origin. The server listens only on this computer. No Python or separate frontend process is required.

1. Choose **Ollama · Local** and select an installed model from the dropdown. Open **Connection details** to inspect the endpoint and capabilities. If Ollama was offline, start it and click **Refresh**. To try a new model, select **Enter a model ID…** and confirm the download when prompted. Choose **Demo** for simulated results.
2. Set the prompt, requests, token cap and **Concurrency**. Choose **Warm** or **Cold** under **Start** and repeated or numbered inputs under **Prompt strategy**. Click **Run benchmark** and keep the tab open.
3. Inspect the latency bars and request details. To compare models, repeat the same settings with a different tag. Click **Open** in history to restore a run or **JSON** to export it.
4. Press Ctrl+C in the terminal to stop the server.

Only one dashboard benchmark can run at a time. `inferlab bench` and `inferlab serve` share history when started in the same directory. Refresh the page after a CLI benchmark to see it.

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

Generated workload steps use schema 4 with a `config.load` object and optional `failures` indexed from 1. Ordinary native Ollama and Demo runs use schema 2. Compatible API runs use schema 3 for nullable token counts and throughput. Look for `wall_ms`, `median_load_ms`, `median_prefill_ms`, `median_decode_ms`, `prefill_tps` and `decode_tps`. Rows follow submission order and include `request_prompt` for numbered inputs. Missing provider timings or undefined rates are omitted. Older records open with warm, repeated, single-worker defaults.

## Troubleshooting

- **Unknown serve command** — Reinstall from the checkout with `cargo install --locked --path crates/inferlab-cli`.
- **Address already in use** — If InferLab is already running, open http://127.0.0.1:8765 or stop the earlier instance with Ctrl+C before restarting.

- **Connection failed** — Open Ollama or run `ollama serve` in a separate terminal. InferLab connects to `127.0.0.1:11434`.
- **Model unavailable** — Check `ollama list`. Use a local library tag without a namespace or cloud suffix.
- **No visible output** — Try a non-reasoning model or increase the dashboard token cap.
- **Xcode license error on macOS** — If standalone Command Line Tools are installed, run `export DEVELOPER_DIR=/Library/Developer/CommandLineTools` in the same terminal and retry.
