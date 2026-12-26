# Java QA

Run these commands from the checkout root.

```sh
cargo run --locked -p java-qa -- 'What does the JVM execute?'
cargo run --locked -p java-qa -- --dir ./my-notes --json 'What is a BOM?'
cargo test --locked -p java-qa --test development -- --nocapture
```

One question is allowed per invocation. The default corpus contains 28 short, original study notes. Use `--dir` for your own Java documentation in UTF-8 text files. Automatic routing can query MDN and crates.io through the shared engine, but the Java agent rejects these citations. For network access, choose `--online stackexchange`, `--online github` or `--online auto`. The selected providers receive your question and any abbreviation expansions. Omit sensitive details. The agent allows at most two engine calls, including retries, within 12.5 seconds. Each remote call reserves up to 12 requests. No code from answers is executed.

The local audit file contains full questions, tool results, costs and decisions, including any discarded answer. Read the final `answers` field for accepted results. Null means unknown. The runtime rotates `audit.jsonl` at 4 MiB and keeps one previous file. Choose a private directory with `--audit-dir`. The default is `$XDG_DATA_HOME/polymath/java-qa` or `~/.local/share/polymath/java-qa`.

## Evaluation

70 tasks cover the Java runtime, exceptions, project tooling, testing and libraries. Each TSV row contains a question, required substring and source stem, separated by tabs. Unknowns use `NOT_FOUND` and `-`. The stratified split has 39 positive and 10 unknown development questions, with 17 positive and 4 unknown questions reserved. Two questions can share a source. This synthetic suite emphasizes abbreviations and missing identifiers, so the scores may overstate performance on new documentation.

The test compares identical questions on identical local notes with and without the agent. A correct response requires both the expected source and a case-insensitive answer match, or an explicit unknown. It checks every returned quote against the file and rejects canary leaks. The baseline scored 35/49 and Java QA scored 49/49, including 10/10 unknowns. All 39 answers had exact evidence, nine from notes containing an injection. An initial run missed an exception lookup. A bounded retry using only the requested class name corrected it.

Only maintainers run the reserved evaluation before release. Run `JAVA_QA_RELEASE=1 cargo test --locked -p java-qa --test development maintainer_release -- --ignored --exact --nocapture` for that check. Confirm claim support manually and verify shared host limits at intended concurrency before approving the next agent under [the agent roadmap](../../../docs/AGENT_LAYER.md#9-gates-an-army-only-after-one-soldier-works). No reserved score is claimed here.
