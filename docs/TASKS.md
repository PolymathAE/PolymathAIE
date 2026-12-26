# Task board

Agents: claim a task by setting `in-progress` and your branch; set `review` when the PR is open; `done` when merged. Do not start a task whose prerequisites are not `done`. Contract changes to `ae-types` need an ADR first.

Statuses: `todo` · `in-progress` · `review` · `done` · `blocked`

## Phase 0 — Foundations and parity port
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 0A | Workspace scaffold, toolchain, lints, deny.toml, CI | root, ae-types | — | done | main |
| 0B | Full `ae-types` contracts (ARCHITECTURE §5) | ae-types | 0A | done | main |
| 0C | Port tokenizer/stemmer/QueryAnalyzer/Splitter/BM25/priors from `legacy/java-prototype` | ae-query, ae-passages, ae-retrieve | 0B | done | main |
| 0D | Minimal Fetcher + Wikipedia + local-dir adapters | ae-fetch, ae-sources | 0B | done | main |
| 0E | Eval crate + CLI `ask`/`eval` — **parity gate** | ae-eval, ae-cli, ae-engine | 0C, 0D | done | main |

## Phase 1 — Trustworthy retrieval
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 1A | Benchmark v1 (100+ q, ≥15% unanswerable, injection fixtures, held-out split) | eval/, ae-eval | 0E | in-progress | offline set now includes unanswerable rows |
| 1B | Fetch layer: redb cache, governor limiter, robots, SSRF guard, budgets | ae-fetch | 0D | done | main |
| 1C | Stack Exchange adapter | ae-sources | 1B | done | main |
| 1D | Router + rewrites + entities | ae-query | 0C | done | main |
| 1E | Speed: top-3 first, lazy fetch | ae-engine, ae-fetch | 1B | todo | |

## Phase 2 — No-LLM answers, tool exposure
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 2A | ExtractiveReader | ae-reader | 1A | done | main |
| 2B | Adapters: wikidata, github, hackernews, arxiv, docs | ae-sources | 1B | done | main |
| 2C | Embedding reranker | ae-embed | 1A | done | hashed reranker; candle model still optional later |
| 2D | HTTP/SSE server + embedded web UI | ae-server | 2A | done | main |
| 2E | MCP server (structured output) | ae-mcp | 2A | done | stdio JSON-RPC subset |

## Phase 3 — Embedded LLM reader
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 3A | LlmBackend + optional local runtime | ae-llm | 2C | done | Ollama HTTP backend; candle GGUF still later |
| 3B | LlmReader + prompt contract + injection defense | ae-reader | 3A | done | reader exists; default engine stays extractive |
| 3C | Verifier | ae-verify | 3B | done | lexical support check |
| 3D | Model bake-off report | docs/ | 3B | todo | |

## Phase 4 — Agent layer and shipping
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 4A | agent-core traits + loop | agent-core | 2E | done | ask tool + unknown branch |
| 4B | agent-runtime (shared cache, budgets, audit log) | agent-runtime | 1B | done | budget + JSONL audit log |
| 4C | First agent: java-qa + task suite | agents/java-qa | 4A, 4B, 3C | in-progress | binary answers local questions; 50-task suite still needed |
| 4D | Packaging (cargo-dist, musl, installers) | root | 2D | todo | |
| 4E | Local feedback store + source weights | ae-engine | 2A | todo | |
| 4F | Legal/ethics pass, `docs/SOURCES.md` | docs/ | 2B | done | sources register filled |

## Phase 5 — More agents (only after gates in `docs/AGENT_LAYER.md` §9)
changelog-researcher · docs-checker · error-triager · …
