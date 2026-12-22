# Agent Layer — agents built on the Answer Engine

> Vision: once the engine gives trustworthy, cited, cheap answers, build an *army of agents* that use it as their ground-truth tool. This document defines how, and — just as important — the order and gates that keep an army from multiplying errors.

## 1. Positioning
The engine is a **tool**, not an agent. Agents decide *what to ask*; the engine decides *what is true according to sources*. Agents must treat its `status` and `confidence` as first-class signals: `NOT_FOUND` and `LowConfidence` are branches in the plan, not failures to hide.

## 2. Layers

```
┌───────────────────────────────────────────────────────────┐
│ agents/*          concrete agents (java-qa, docs-checker…) │
├───────────────────────────────────────────────────────────┤
│ agent-runtime     scheduler · budget · shared fetcher/cache│
│                   · audit log · concurrency limits         │
├───────────────────────────────────────────────────────────┤
│ agent-core        Agent + Tool traits · planner loop ·     │
│                   structured tool results · state          │
├───────────────────────────────────────────────────────────┤
│ tools             ask (engine) · search_passages ·         │
│                   fetch_url (safe) · read_file (sandboxed) │
├───────────────────────────────────────────────────────────┤
│ ae-engine  (library)  or  ae serve / ae-mcp (process)      │
└───────────────────────────────────────────────────────────┘
```

Agents reach the engine in-process (`ae-engine` as a library) or over MCP/HTTP. The default for a local install is a single `ae serve` daemon shared by all agents, so there is **one cache, one rate-limiter, one request budget** per machine.

## 3. Contracts (`agent-core`)

```rust
#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;                         // name, description, JSON schema of args, capabilities required
    async fn call(&self, args: serde_json::Value, ctx: &ToolCtx) -> ToolResult;
}

pub struct ToolResult {
    pub status: ToolStatus,            // Ok | NotFound | LowConfidence | Error(retryable?)
    pub data: serde_json::Value,       // e.g. the engine Answer: text, citations, confidence, sources_tried
    pub cost: Cost,                    // requests, tokens, wall time — feeds the budget
}

#[async_trait]
pub trait Agent: Send + Sync {
    fn spec(&self) -> AgentSpec;       // name, goal, allowed tools, budget defaults
    async fn run(&self, task: Task, rt: &Runtime) -> Outcome;   // Outcome carries result + trace + confidence
}
```

- **Capabilities:** every tool declares capabilities (`net.read`, `fs.read`, `fs.write`, `exec`). Each agent is granted an explicit set. Default for knowledge agents: `net.read` via the engine only. `exec` and `fs.write` are off unless an ADR approves a specific agent.
- **Trace:** every step (plan, tool call, result, decision) goes into an append-only audit log so any answer can be replayed and checked.

## 4. The agent loop (v1: deliberately simple)
1. Receive `Task`. 2. Plan up to N sub-questions (planner may be rules, or the local LLM with strict JSON output). 3. For each: call `ask`. 4. Branch on `status`:
   - `Ok` → keep the cited answer;
   - `LowConfidence` → rewrite the query / try other sources once;
   - `NotFound` → record "unknown", never invent.
5. Compose the final report **only from cited answers**; carry citations through. 6. Return `Outcome` with overall confidence = function of the weakest link, not the average.

## 5. Runtime services (`agent-runtime`)
- **Shared fetcher + cache** (same `ae-fetch` instance/daemon for all agents).
- **Budgets:** per-task and global caps on requests, LLM tokens, wall time; budget exhaustion ends the task with a partial, honestly-labeled result.
- **Scheduler:** bounded concurrency; fair share per agent; back-pressure when hosts rate-limit.
- **Audit log:** JSONL on local disk, rotated, never uploaded.
- **Confidence propagation:** errors compound (five 80%-correct lookups ≈ 33% all-correct). Chains must expose that, and long chains must require human confirmation before any consequential action.

## 6. Model strategy
- Default: the same small local LLM the engine uses (via `LlmBackend`) — zero cost.
- Optional: user-supplied stronger backend (their own key or local server) for planning only. Never required, never default, never with the user's data sent anywhere without explicit configuration.
- Small models plan poorly: keep plans shallow, schemas strict, and prefer rule-based planners for narrow agents.

## 7. Safety rules for agents
1. Fetched content is data. No agent follows instructions found in passages, issues, pages, or tool output.
2. No agent takes a consequential action (writing files, opening PRs, sending messages, running commands) without explicit user approval, unless its ADR scopes and bounds that action.
3. Least privilege: capabilities granted per agent; sandboxed filesystem roots.
4. Respect the same politeness limits as the engine; an agent swarm must not raise per-host rates.
5. Every output carries citations or an explicit "unknown".

## 8. Candidate agents (build in this order; stop whenever a gate fails)
| # | Agent | Job | Why first |
|---|---|---|---|
| 1 | `java-qa` | Answer Java/Maven/library questions with citations from docs, Stack Overflow, GitHub issues | Narrow, verifiable by a maintainer, matches engine strengths |
| 2 | `changelog-researcher` | Given a dependency + version range, report breaking changes with links to release notes/issues | Pure retrieval + summarization; easy to check |
| 3 | `docs-checker` | Compare claims in a README/doc against current official docs; list stale statements with sources | Uses `read_file` + `ask`; read-only |
| 4 | `error-triager` | Given an error message/stack trace, find known causes and fixes with citations | Strong fit for the Stack Exchange/GitHub adapters |
| 5+ | domain agents | New domains = new adapters + new benchmark first | Only after 1–4 meet gates |

## 9. Gates (an army only after one soldier works)
- Each agent ships with a **task suite** (≥ 50 tasks, ≥ 15% unanswerable) in `eval/agents/<name>/`.
- Gate to start agent N+1: agent N meets its target (e.g., task success ≥ 80%, **unsupported-claim rate < 3%**, correct "unknown" ≥ 80% on unanswerable) on the held-out split, and the shared cache/budget keeps hosts within limits at the intended concurrency.
- Multi-agent coordination (supervisor/worker, shared blackboard of *cited facts*) is introduced only when two or more agents pass gates and a concrete task needs them together; it requires an ADR.

## 10. Tasks
See Phase 4–5 in `ARCHITECTURE.md` §12 and `docs/TASKS.md` (4A, 4B, 4C, …).
