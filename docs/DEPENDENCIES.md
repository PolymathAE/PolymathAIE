# Dependencies

Every dependency is recorded here with the reason, license, and the date it was verified. Pure-Rust policy: see `docs/adr/0001-pure-rust.md`.

| Crate | Used in | Why | License | Verified |
|---|---|---|---|---|
| serde / serde_json | workspace | Serialization | MIT OR Apache-2.0 | 2026-12-26 |
| thiserror | libraries | Error enums | MIT OR Apache-2.0 | 2026-12-26 |
| anyhow | binaries | CLI error reporting | MIT OR Apache-2.0 | 2026-12-26 |
| async-trait | fetch, sources, reader | Async traits | MIT OR Apache-2.0 | 2026-12-26 |
| tokio / tokio-stream | engine, server, CLI | Async runtime and SSE | MIT | 2026-12-26 |
| reqwest | fetch, llm, server tests | HTTP with rustls | MIT OR Apache-2.0 | 2026-12-26 |
| axum | ae-server | Loopback HTTP/SSE | MIT | 2026-12-26 |
| clap | CLI and java-qa | Argument parsing | MIT OR Apache-2.0 | 2026-12-26 |
| governor | ae-fetch | Per-host rate limits | MIT | 2026-12-26 |
| redb | ae-fetch | Pure-Rust disk cache | MIT OR Apache-2.0 | 2026-12-26 |
| scraper | ae-passages | HTML cleaning | ISC | 2026-12-26 |
| regex / once_cell | query, passages, reader | Token and sentence rules | MIT OR Apache-2.0 | 2026-12-26 |
| url | fetch, sources | URL parsing | MIT OR Apache-2.0 | 2026-12-26 |
| tracing | libraries | Structured logs | MIT | 2026-12-26 |
| wiremock / tempfile | tests | Offline HTTP and temp dirs | MIT OR Apache-2.0 | 2026-12-26 |
| webpki-roots | via reqwest/rustls | TLS roots | CDLA-Permissive-2.0 | 2026-12-26 |

Banned in the default build: `openssl`, `native-tls`, `ort`, `llama-cpp-*`, `rusqlite` (bundled), anything needing Python at build or run time.
