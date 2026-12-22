# ADR 0001 — Pure Rust

**Status:** accepted

## Context
The project must ship as a single binary users can download and run with zero setup and zero running cost. The earlier Java prototype proved the retrieval idea; the product is being rewritten.

## Decision
All project code is Rust. Inference (embeddings, LLM) uses pure-Rust frameworks (`candle`; `tract` if an ONNX model is unavoidable). No Python, no C++ inference runtimes (`llama.cpp`, ONNX Runtime), no bundled C databases (SQLite).

## Honest scope
Strictly zero C is not achievable: TLS crates (e.g. `ring` under `rustls`) include C/assembly at build time. That is accepted. The rule is: *no extra toolchains or system libraries for users or contributors, and no C/C++ runtimes for inference or storage*.

## Consequences
- Pure-Rust inference may be slower than tuned C++; mitigated by the `LlmBackend` trait (an optional external local runtime such as Ollama may be used by users who want speed) and by early benchmarking (tasks 3A, 3D).
- Single static binaries per OS via `cargo-dist` / musl.
- `deny.toml` enforces the ban list.
