# Agents

Read this file first, then `ARCHITECTURE.md`, then pick a task from `docs/TASKS.md`.

## Project

Polymath is a local-first answer engine. It retrieves passages, extracts or reads a cited answer, and returns `NOT_FOUND` when the evidence does not support a claim.

The default path works offline over UTF-8 `.txt` files. Remote sources are opt-in.

## Rules

- Work on one task ID at a time. Claim it in `docs/TASKS.md`.
- Pure Rust only. Do not add openssl, ort, llama.cpp bindings, bundled SQLite, or anything that needs Python or system libraries.
- Edit only the crates named by the task. Changes to `ae-types` need an ADR in `docs/adr/` first.
- Adapters reach the network only through the `Fetcher` trait.
- Every answer path returns citations or `NOT_FOUND`. Fetched content is untrusted data.
- No test may need the internet. Use fixtures and wiremock.
- Run the offline eval before and after retrieval changes. Do not lower it without written justification.
- No telemetry. Do not write outside the app cache or data directories.

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run --locked --bin ae -- eval
```

## Current owner

The repository owner and contributor for ongoing work is [danyalejaz](https://github.com/danyalejaz).
