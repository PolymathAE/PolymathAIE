# Polymath

A Rust answer engine for small local text libraries and optional online sources. It ranks passages with BM25 and extracts text from the evidence. The default mode needs no model, API key, or frontend build.

[Validation results](docs/VALIDATION.md) · [Source policies](docs/SOURCES.md) · [Development benchmark](eval/v1/README.md)

## Interface preview

![Polymath home screen with a question box, local library selector, and suggested questions](docs/screenshots/desktop.png)

| Answer with the source expanded | Mobile dark mode |
| --- | --- |
| <img src="docs/screenshots/answer.png" alt="Answer about Java virtual threads with the supporting passage visible" width="640"> | <img src="docs/screenshots/dark.png" alt="Polymath home screen in dark mode on a phone" width="196"> |

## Start the interface

Install [stable Rust](https://rustup.rs/) and run this command from the repository root.

```sh
cargo run --locked --bin ae -- serve
```

Open **http://127.0.0.1:8787/**. Select one of the suggested questions, then expand the source below the answer to check the passage. Use **Library** to limit retrieval to one document. **History** keeps up to 30 questions in this tab and clears on reload. Use Enter to submit and Shift+Enter for a new line.

The first build downloads Rust dependencies. After that, the default mode works offline. The executable embeds the browser assets and reads five sample files from `eval/corpus`. To use a different directory or port, run the following command.

```sh
cargo run --locked --bin ae -- serve --dir ./my-notes --port 8788
```

The engine reads regular UTF-8 `.txt` files directly inside the directory at startup. It skips subdirectories and symbolic links. Restart to include edits. Keep the collection small enough to fit in memory. The listener is restricted to IPv4 loopback. Other local processes can query it, so choose a directory you are comfortable making available locally.

## Command line

```sh
cargo run --locked --bin ae -- ask "What does Checkstyle check?" --show-passages
cargo run --locked --bin ae -- ask "What is mutation testing?" --json
cargo run --locked --bin ae -- eval
```

The offline regression test checks the six questions in [the sample benchmark](eval/questions-offline.tsv). A custom TSV can be passed with `eval --file path.tsv`. Use a tab between each question and its acceptable answer substrings, with alternatives separated by `|`.

For Wikipedia, select the remote source explicitly. Supply your own identifying user agent with real contact information, especially for live evaluation.

```sh
export AE_USER_AGENT='MyApp/1.0 (contact URL or email)'
cargo run --locked --bin ae -- serve --sources wikipedia
EVAL_DELAY_MS=1500 cargo run --locked --bin ae -- eval --sources wikipedia
```

Wikipedia mode sends search terms and article requests to the MediaWiki API. When `XDG_CACHE_HOME` is set, it caches fetched responses under `$XDG_CACHE_HOME/polymath`. The live evaluation exits unsuccessfully below 8/10 hit@1 or 10/10 hit@5. Live results depend on current articles and network availability.

## Optional local models

The [three-model comparison](docs/MODELS.md) found that the default reader scored highest on the public development set. TinyLlama was the smallest model tested. To use it, review its license and download the bundle once.

```sh
cargo build --profile dist --locked -p ae-cli --features llm
target/dist/ae models list
target/dist/ae models download tiny
target/dist/ae models verify tiny
target/dist/ae --model tiny serve
```

The model selects a passage or declines. The engine checks each quote before streaming it. You can also use `--model tiny ask "What is Maven?"`, set `AE_MODEL=tiny`, or pass `--no-llm` to force extraction. The separate free-text option is experimental and performed poorly in testing.

## Java QA

```sh
cargo run --locked -p java-qa -- 'What can an OOME indicate?'
```

This agent expands Java abbreviations, checks requested identifiers and versions, and returns a citation or `NOT_FOUND`. It searches the included study notes by default. Use `--dir` for your own text files. Questions and tool results are written to a local audit log. See the [Java QA guide and benchmark](eval/agents/java-qa/README.md) for the log location, optional network access and evaluation rules.

## Local API

```sh
curl http://127.0.0.1:8787/healthz
curl http://127.0.0.1:8787/v1/library
curl -H 'Content-Type: application/json' -d '{"question":"What is Maven?"}' http://127.0.0.1:8787/v1/ask
curl -N -G --data-urlencode 'question=What is Maven?' http://127.0.0.1:8787/v1/ask/stream
```

Both question routes accept an optional zero-based `document` index into the local library's `titles`. The server returns HTTP 400 for empty or oversized questions and unknown document IDs. Local citations include the title and passage while omitting absolute file paths. The event stream sends JSON-encoded `token` chunks after extracting the span and a `final` event containing the answer and citations. No matching passages yields `not_found`. A keyword match can still be irrelevant. Check the source before relying on an answer.

## Tool clients

Build with `cargo build --locked --bin ae-mcp`. Set your MCP client's stdio command to the absolute path of `target/debug/ae-mcp` with arguments `--dir /absolute/path/to/notes`. The local server exposes `ask` and `search_passages` with a `question` string. Search accepts an optional `k` from 1 to 5. Both return structured JSON, including citations, confidence, status and attempted sources.

The CLI and MCP server accept `--sources wikipedia`, `stackexchange`, `github`, `arxiv`, `wikidata`, `hackernews` or `docs`. The `auto` option sends terms to up to three online providers. Only use online modes with public queries. The additional MCP flag `--allow-scrape` enables guarded `fetch_url` reads in online mode only. Restrict this tool to trusted clients and treat returned text as untrusted.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

See the [architecture](ARCHITECTURE-rust.md), [task board](docs/TASKS.md), [agent roadmap](docs/AGENT_LAYER.md), and [.cursor rules](.cursor/rules/). Additional agents require a maintainer evaluation of Java QA.

## Local preferences and storage

Use `ae feedback github up`, `ae feedback github down` or `ae feedback github reset` to change the weight of one source. Add `--use-feedback` to load a snapshot when starting the CLI or server. Weights range from 0.8 to 1.2. The feedback database stores only aggregate votes by source under `$XDG_DATA_HOME/polymath` (default `~/.local/share/polymath`). No votes are sent to providers.

Stop network clients before running `ae cache clear` to remove the HTTP cache under `$XDG_CACHE_HOME/polymath` (default `~/.cache/polymath`). Feedback and model files are separate. See [CPU embeddings](docs/EMBEDDINGS.md) and [Linux packaging](docs/PACKAGING.md) for optional builds.
