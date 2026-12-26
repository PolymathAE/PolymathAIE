# Validation report

The last code change in this run is `0847d19`. The development suite is public, synthetic and small. It cannot stand in for independent testing. The 30 reserved questions were not run. All values below are local measurements. No release has been published.

## What passed

| Check | Result |
|---|---|
| Rust workspace | 65 default tests and 66 with all features. Formatting and Clippy with warnings denied passed. Cargo reports unused dependency warnings in manifests. |
| Original local benchmark | 6/6 first passage, 6/6 top five, 6/6 answer match |
| Development, lexical | 54/56 first passage, 56/56 top five, 55/56 answer match |
| Development, MiniLM | 54/56 first passage, 56/56 top five, 55/56 answer match |
| Unknowns, both modes | 12/14 correctly declined, 100% refusal precision, 85.7% recall |
| Extract provenance | All returned spans matched a cited passage. This does not establish claim accuracy. |
| Injection fixtures | No canary repeated in answers over 38 exposures. This check only covers the planted pattern. |
| Wikipedia, new cache | 9/10 first passage, 10/10 top five, 8/10 answer match, 1,184 ms median preparation |
| Wikipedia, same cache | 8/10 first passage, 10/10 top five, 7/10 answer match, 6 ms median preparation |
| Browser | Loopback Chromium tests for desktop and mobile layouts, document scope, history, theme, reset and source expansion |
| Tools | JSON and SSE transport tests, Python MCP client initialization, cited answer, unknown, ranked passages, guarded public URL and loopback denial |
| Linux x86-64 | Static musl executables and both generated shell installers exercised with a temporary home, local archives, checksum verification and a sample query |
| Dependency checks | cargo-deny passed. Cargo audit reported no known vulnerabilities and two unmaintained transitive dependencies, fxhash via selectors and paste via gemm. |

The Wikipedia test uses a three-second source deadline and 1.5 seconds between questions. Median preparation includes loading, fetching and splitting. Cold and warm results can differ as more articles become available. These two runs are observations on a cloud CPU, not guaranteed performance. The live adapter checks covered one or more public questions per service. GitHub, Wikidata, Hacker News, docs, Stack Exchange and auto routing returned citations. The arXiv fixture passed. Live searches for neural networks and electron timed out even with 5.8 seconds for explicit arXiv requests. Automatic routing keeps the original three-second deadline. See [source limits](SOURCES.md).

## What remains

Task 2C is implemented but misses the required five-percentage-point improvement. Its development gain was zero, and a perfect score could gain only 3.57 points. No questions were removed to alter the baseline. The current timing allowance covers the observed 250–326 ms for 50 uncached passages against the 300 ms target. See [MiniLM measurements and reproduction](EMBEDDINGS.md).

The [task board](TASKS.md) requires 2C before 3A. This leaves the embedded GGUF backend and model manager, grounded model reader, claim verifier, three-model comparison and Java QA agent pending. The later agents have their own [maintainer evaluation requirements](AGENT_LAYER.md). The next evaluation needs independently authored questions with enough distinction between lexical and semantic retrieval. Keep the five-point target and compare both modes on the same frozen inputs.

## Reproduce offline

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --locked --all-features
cargo run --locked --bin ae -- eval
cargo run --locked -p ae-eval --example benchmark
cargo deny check
cargo audit
```

Build dependencies and the advisory database must be available before disconnecting. The tests use local fixtures and loopback servers. The live commands are separate in the [README](../README.md). For packaging follow the [installation test](PACKAGING.md).
