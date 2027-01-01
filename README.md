# InferLab

How fast does your model answer? How many requests can it handle at once? Connect InferLab to a running model and measure both from your browser.

## 1. Open InferLab

If you already have InferLab, run this in a terminal and open the link it prints.

```sh
inferlab serve
```

<details>
<summary>First time? Install InferLab</summary>

Install [Git](https://git-scm.com/downloads) and [Rust](https://rustup.rs/), then run these commands in a terminal.

```sh
git clone https://github.com/iron-24/InferLab.git
cd InferLab
cargo install --locked --path crates/inferlab-cli
inferlab serve
```

If you already have the project folder, run the last two commands from inside it.

</details>

## 2. Choose your model

| What you have | What to do in **Configuration** |
| --- | --- |
| A vLLM or OpenAI-compatible server | Click **+ Add server**, paste the API address, enter a key if needed and click **Test connection**. Choose a model and click **Use connection**. |
| A model running locally | Choose **Ollama · Local** or **Local API · 8000**, then select your model. |
| No model yet | Choose **Demo · Simulated data** to explore the dashboard. |

Already serving a model on a GPU? Use its API address, for example `https://gpu.example.org/v1`. You can leave the model on that machine. Use a trusted server because it receives your prompts. Keys are session-only by default.

## 3. Run your first benchmark

Click **Quick benchmark**. InferLab sends one warm-up and three measured requests with a sample prompt.

- **First visible text** tells you how long you wait for the answer to start.
- **Full response** tells you how long the entire answer takes.
- **Throughput** shows output tokens per second when the server reports token counts.

## Try an experiment

With a real model selected, set **Requests** to `4` and **Max tokens** to `16`. Click **Generate workload**. Choose **Concurrency sweep**, keep `1, 2, 4` and click **Run workload**. This sends 12 measured requests plus three warm-ups. Compare **Achieved /s** with **P95 ms**. If four simultaneous requests barely improve completions but slow down the longest waits, try two.

Runs are saved in the local `runs/` folder and can include prompts and responses. Press **Ctrl+C** in the terminal to stop InferLab.

[Connection help](docs/guide.md#add-a-server) · [Compare engines](docs/guide.md#compare-engines-with-a-saved-workload) · [Share results](docs/guide.md#share-a-report-or-repeat-an-experiment) · [Full guide and CLI](docs/guide.md)
