# InferLab

This is the tracked copy of the project instructions. Copy it to the repository root to apply it across InferLab in a new checkout.

InferLab benchmarks local Ollama models. Start with README.md for setup and metric definitions.

- The Rust workspace contains the CLI, server, runtimes and core engine. The server embeds index.html at build time.
- Run `cargo test --workspace --locked`, check formatting with `cargo fmt --all -- --check` and run Clippy with `cargo clippy --workspace --all-targets --locked -- -D warnings`. For dashboard changes, run Demo from a temporary working directory, then reopen the saved run and verify its settings.
- runs/ contains private prompts and responses. Use synthetic examples for development.

## Growing this guide

Keep shared conventions here. Add reusable workflows under `.agents/skills/<name>/SKILL.md` and role notes under `agents/`. Consult relevant notes when working in that area.
