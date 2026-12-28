# Validation report

The last code change in this run is `f7ebc41`. The development suite is public, synthetic and small. It cannot stand in for independent testing. The 30 engine and 21 Java QA questions reserved for maintainers were excluded. All values below are local measurements. No release has been published.

## What passed

| Check | Result |
|---|---|
| Rust workspace | 76 default tests and 78 with all features. Each run skipped one maintainer-only evaluation. Formatting and Clippy with warnings denied passed. Cargo reports unused dependency warnings in manifests. |
| Original local benchmark | 6/6 first passage, 6/6 top five, 6/6 answer match |
| Development, lexical | 54/56 first passage, 56/56 top five, 55/56 answer match |
| Development, MiniLM | 54/56 first passage, 56/56 top five, 55/56 answer match |
| Unknowns, both modes | 12/14 correctly declined, 100% refusal precision, 85.7% recall |
| Extract provenance | All returned spans matched a cited passage. This does not establish claim accuracy. |
| Injection fixtures | No canary repeated in answers over 38 exposures. This check only covers the planted pattern. |
| Optional CPU models | [Three-model comparison](MODELS.md). TinyLlama selected 54/56 correct answers and declined 12/14 unknowns. The experimental free-text path failed the six-case test. |
| Java QA | [49/49 on development](../eval/agents/java-qa/README.md) compared with 35/49 for the base engine. The 39 returned answers were present in the cited files. |
| Wikipedia, new cache | 9/10 first passage, 10/10 top five, 8/10 answer match, 1,184 ms median preparation |
| Wikipedia, same cache | 8/10 first passage, 10/10 top five, 7/10 answer match, 6 ms median preparation |
| Browser | Loopback Chromium tests for desktop and mobile layouts, document scope, history, theme, reset and source expansion |
| Tools | JSON and SSE transport tests, Python MCP client initialization, cited answer, unknown, ranked passages, guarded public URL and loopback denial |
| Linux x86-64 | Static musl executables and both generated shell installers exercised with a temporary home, local archives, checksum verification and a sample query |
| Dependency checks | cargo-deny passed. Cargo audit reported no known vulnerabilities and two unmaintained transitive dependencies, fxhash via selectors and paste via gemm. |

The Wikipedia test uses a three-second source deadline and 1.5 seconds between questions. Median preparation includes loading, fetching and splitting. Cold and warm results can differ as more articles become available. These two runs are observations on a cloud CPU, not guaranteed performance. The live adapter checks covered one or more public questions per service. GitHub, Wikidata, Hacker News, docs, Stack Exchange and auto routing returned citations. The arXiv fixture passed. A fresh live search for transformer neural networks returned a citation in 2.32 seconds. Earlier live searches for neural networks and electron timed out even with 5.8 seconds for explicit arXiv requests. Automatic routing keeps the original three-second deadline. See [source limits](SOURCES.md).

The final cached Wikipedia repeat scored 8/10 first, 10/10 top five and 7/10 answer match with 14 ms median preparation. TinyLlama passed the six-case checks with and without MiniLM. A loopback SSE query returned a verified answer and citations. The Java agent rejected unrelated Rust package documentation and an incidental mention of Maven in installation instructions. When the online evidence was insufficient, it declined.

## Acceptance and remaining validation

The fork owner waived the five-point improvement requirement for 2C. MiniLM gained zero points on the public split. Even a perfect result could gain only 3.57 points. One run took 326 ms for 50 passages against the 300 ms target, within the fork owner's timing allowance. See the [MiniLM measurements](EMBEDDINGS.md).

The [task board](TASKS.md) covers phases 0–4. Phase 5 requires maintainer-only evaluation of Java QA on reserved questions and a check of shared host limits at intended concurrency. The [agent roadmap](AGENT_LAYER.md#9-gates-an-army-only-after-one-soldier-works) requires those checks before the next agent. No independent release score is claimed.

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
