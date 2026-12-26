# Task board

Agents: claim a task by setting `in-progress` and your branch; set `review` when the PR is open; `done` when merged. Do not start a task whose prerequisites are not `done`. Contract changes to `ae-types` need an ADR first.

Statuses: `todo` · `in-progress` · `review` · `done` · `blocked`

## Phase 0 — Foundations and parity port
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 0A | Workspace scaffold, toolchain, lints, deny.toml, CI | root, ae-types | — | done | work/0e-parity |
| 0B | Full `ae-types` contracts (ARCHITECTURE §5) | ae-types | 0A | done | work/0e-parity |
| 0C | Port tokenizer/stemmer/QueryAnalyzer/Splitter/BM25/priors from `legacy/java-prototype` | ae-query, ae-passages, ae-retrieve | 0B | done | work/0e-parity |
| 0D | Minimal Fetcher + Wikipedia + local-dir adapters | ae-fetch, ae-sources | 0B | done | work/0e-parity |
| 0E | Eval crate + CLI `ask`/`eval` — **parity gate** | ae-eval, ae-cli, ae-engine | 0C, 0D | done | work/0e-parity |

## Phase 1 — Trustworthy retrieval
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 1A | Benchmark v1 (100+ q, ≥15% unanswerable, injection fixtures, held-out split) | eval/, ae-eval | 0E | done | work/1a-benchmark |
| 1B | Fetch layer: redb cache, governor limiter, robots, SSRF guard, budgets | ae-fetch | 0D | done | work/1b-policies |
| 1C | Stack Exchange adapter | ae-sources | 1B | done | work/1c-attribution |
| 1D | Router + rewrites + entities | ae-query | 0C | done | work/1d-router |
| 1E | Speed: top-3 first, lazy fetch | ae-engine, ae-fetch | 1B | done | work/1e-batched |

## Phase 2 — No-LLM answers, tool exposure
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 2A | ExtractiveReader | ae-reader | 1A | done | work/2a-reader |
| 2B | Adapters: wikidata, github, hackernews, arxiv, docs | ae-sources | 1B | done | work/2b-live |
| 2C | Embedding reranker (candle) | ae-embed | 1A | done | work/2c-waiver |
| 2D | HTTP/SSE server + embedded web UI | ae-server | 2A | done | work/2d-sse |
| 2E | MCP server (structured output) | ae-mcp | 2A | done | work/2e-mcp |

See [validation results](VALIDATION.md) for the 2C accuracy gate. Its measured gain is zero. The fork owner waived the five-point improvement requirement and accepted the measured timing overrun.

## Phase 3 — Embedded LLM reader
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 3A | LlmBackend + candle GGUF + model manager | ae-llm | 2C | done | work/3a-gguf |
| 3B | LlmReader + prompt contract + injection defense | ae-reader | 3A | done | work/3b-reader |
| 3C | Verifier | ae-verify | 3B | done | work/3c-verify |
| 3D | [Model bake-off report](MODELS.md) | docs/ | 3B | done | work/3d-report |

## Phase 4 — Agent layer and shipping
| ID | Task | Crate(s) | Needs | Status | Branch / owner |
|---|---|---|---|---|---|
| 4A | agent-core traits + loop | agent-core | 2E | done | work/4a-agent |
| 4B | agent-runtime (shared cache, budgets, audit log) | agent-runtime | 1B | done | work/4b-runtime |
| 4C | [Java QA agent and task suite](../eval/agents/java-qa/README.md) | agents/java-qa | 4A, 4B, 3C | done | work/4c-java |
| 4D | Packaging (cargo-dist, musl, installers) | root | 2D | done | work/4d-dist |
| 4E | Local feedback store + source weights | ae-engine | 2A | done | work/4e-feedback |
| 4F | Legal/ethics pass, `docs/SOURCES.md` | docs/ | 2B | done | work/4f-sources |

## Phase 5 — More agents (only after gates in `docs/AGENT_LAYER.md` §9)
Awaiting maintainer evaluation of Java QA and shared host limits. The next agents in order are changelog-researcher, docs-checker and error-triager.
