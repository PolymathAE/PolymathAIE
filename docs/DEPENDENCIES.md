# Dependencies

Every dependency is recorded here with the reason, license, and the date it was verified. Verify name, version, features, license, and maintenance **before** adding. Pure-Rust policy: see `docs/adr/0001-pure-rust.md`.

| Crate | Used in | Why | License | Verified |
|---|---|---|---|---|
| serde | ae-types (workspace) | Serialization derives for core data types | MIT OR Apache-2.0 | 2026-12-22 |
| thiserror | ae-types, ae-engine, ae-fetch | Ergonomic error enums for library crates | MIT OR Apache-2.0 | 2026-12-22 |
| async-trait | ae-fetch, ae-sources | Implement asynchronous source and fetch traits | MIT OR Apache-2.0 | 2026-12-26 |
| tokio | ae-eval, ae-sources | Asynchronous evaluation and blocking file workers | MIT | 2026-12-26 |
| reqwest | ae-server tests | Exercise the loopback API over HTTP | MIT OR Apache-2.0 | 2026-12-26 |
| candle-core, candle-nn, candle-transformers 0.11.1 | ae-embed | Optional CPU BERT inference with safe buffered safetensors | MIT OR Apache-2.0 | 2026-12-26 |
| tokenizers 0.23.2 | ae-embed | WordPiece with fancy-regex, default native features disabled | Apache-2.0 | 2026-12-26 |
| sha2 0.10 | ae-embed | Check model digests before parsing | MIT OR Apache-2.0 | 2026-12-26 |
| redb 2.6.4 | ae-engine, ae-fetch | Local bounded source preferences and response cache | MIT OR Apache-2.0 | 2026-12-26 |
| httpdate 1.0.4 | ae-fetch | Parse HTTP Retry-After dates | MIT OR Apache-2.0 | 2026-12-26 |
| candle-core and candle-transformers 0.11.1, tokenizers 0.23.2 | ae-llm | Optional CPU-only GGUF decoding and matching tokenizer with fancy-regex | MIT OR Apache-2.0 (Candle), Apache-2.0 (tokenizers) | 2026-12-26 |
| sha2 0.10, tempfile 3 | ae-llm | Validate model integrity and stage atomic installs | MIT OR Apache-2.0 | 2026-12-26 |

Banned in the default build: `openssl`, `native-tls`, `ort`, `llama-cpp-*`, `rusqlite` (bundled), anything needing Python at build or run time.

The locked `webpki-roots` certificate dataset uses CDLA-Permissive-2.0. The cargo-deny exception applies only to this public trust store. Include the license from the crate in distributions.
