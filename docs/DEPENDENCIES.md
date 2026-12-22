# Dependencies

Every dependency is recorded here with the reason, license, and the date it was verified. Verify name, version, features, license, and maintenance **before** adding. Pure-Rust policy: see `docs/adr/0001-pure-rust.md`.

| Crate | Used in | Why | License | Verified |
|---|---|---|---|---|
| serde | ae-types (workspace) | Serialization derives for core data types | MIT OR Apache-2.0 | 2026-12-22 |
| thiserror | ae-types (workspace) | Ergonomic error enums for library crates | MIT OR Apache-2.0 | 2026-12-22 |

Banned in the default build: `openssl`, `native-tls`, `ort`, `llama-cpp-*`, `rusqlite` (bundled), anything needing Python at build or run time.
