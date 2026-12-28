#![forbid(unsafe_code)]
//! Bounded read-only planning over structured tools.
use ae_types::{Answer, Status};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Resource reservation. Remote asks reserve the engine's maximum of 12 requests.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
pub struct Cost {
    /// Request units reserved.
    pub requests: u32,
    /// Maximum generated tokens.
    pub tokens: u32,
    /// Wall time in milliseconds.
    pub ms: u64,
}
/// A single read-only capability.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Capability {
    /// Engine-managed web access.
    NetRead,
    /// The preloaded corpus only.
    CorpusRead,
}
/// Declarative tool contract.
pub struct ToolSpec {
    /// Stable name.
    pub name: &'static str,
    /// Human-readable documentation.
    pub description: &'static str,
    /// JSON schema.
    pub schema: Value,
    /// Required grant.
    pub capability: Capability,
    /// Maximum resources per call.
    pub reserve: Cost,
}
/// Status used to decide whether to retry or abstain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ToolStatus {
    /// Supported answer.
    Ok,
    /// No supporting passage.
    NotFound,
    /// One rewrite is permitted.
    LowConfidence,
    /// Failed invocation.
    Error {
        /// Whether another attempt may help.
        retryable: bool,
    },
}
/// Response from a bounded tool invocation.
#[derive(Debug, Serialize)]
pub struct ToolResult {
    /// Decision signal.
    pub status: ToolStatus,
    /// Structured answer.
    pub data: Value,
    /// Resource accounting.
    pub cost: Cost,
}
/// Scope granted to the current tool.
pub struct ToolCtx {
    /// Approved read target.
    pub grant: Capability,
}
/// An asynchronous, capability-scoped operation.
#[async_trait]
pub trait Tool: Send + Sync {
    /// Declare inputs and permissions.
    fn spec(&self) -> ToolSpec;
    /// Execute one operation.
    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolResult;
}
/// Engine adapter. All clones reference the same engine cache.
pub struct Ask(pub ae_engine::Engine);
#[async_trait]
impl Tool for Ask {
    fn spec(&self) -> ToolSpec {
        let local = self.0.source() == "local";
        ToolSpec {
            name: "ask",
            description: "Read cited evidence",
            schema: json!({"type":"object","required":["question"],"properties":{"question":{"type":"string","maxLength":4096}}}),
            capability: if local {
                Capability::CorpusRead
            } else {
                Capability::NetRead
            },
            reserve: Cost {
                requests: if local { 1 } else { 12 },
                tokens: 0,
                ms: 6000,
            },
        }
    }
    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolResult {
        let start = Instant::now();
        let spec = self.spec();
        let mut result = ToolResult {
            status: ToolStatus::Error { retryable: false },
            data: Value::Null,
            cost: spec.reserve,
        };
        if ctx.grant == spec.capability {
            if let Some(q) = args["question"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
            {
                if let Ok(r) = self.0.ask(q).await {
                    result.status = match r.answer.status {
                        Status::Ok => ToolStatus::Ok,
                        Status::NotFound => ToolStatus::NotFound,
                        Status::LowConfidence => ToolStatus::LowConfidence,
                    };
                    result.data = json!(r.answer);
                }
            }
        }
        result.cost.ms = ae_types::duration_ms(start.elapsed());
        result
    }
}
/// Per-run limits and least privilege.
pub struct AgentSpec {
    /// Agent name.
    pub name: &'static str,
    /// Intended use.
    pub goal: &'static str,
    /// Only this named tool is allowed.
    pub tool: &'static str,
    /// Required grant.
    pub grant: Capability,
    /// Maximum resources.
    pub budget: Cost,
    /// Maximum sub-questions.
    pub max_steps: usize,
}
/// One question per line, in order of priority.
pub struct Task(pub String);
/// Report in plan order. Missing answers are explicit unknowns.
#[derive(Serialize, Debug, Default)]
pub struct Outcome {
    /// Supported answers or null for unknown.
    pub answers: Vec<Option<Answer>>,
    /// Weakest confidence. Unknowns contribute zero.
    pub confidence: f32,
    /// True if interrupted by resource or permission limits.
    pub partial: bool,
    /// Append-only decision history.
    pub trace: Vec<Value>,
    /// Total consumption.
    pub cost: Cost,
}
/// Runtime boundary so tests can substitute a fake tool.
pub struct Runtime<'a> {
    /// Single allowed read operation.
    pub tool: &'a dyn Tool,
}
/// Task handler.
#[async_trait]
pub trait Agent: Send + Sync {
    /// Permissions and budgets.
    fn spec(&self) -> &AgentSpec;
    /// Produce a structured outcome.
    async fn run(&self, task: Task, rt: &Runtime<'_>) -> Outcome;
}
/// Simple planner using only the user's input to derive questions.
pub struct Planner(pub AgentSpec);
#[async_trait]
impl Agent for Planner {
    fn spec(&self) -> &AgentSpec {
        &self.0
    }
    async fn run(&self, task: Task, rt: &Runtime<'_>) -> Outcome {
        let start = Instant::now();
        let spec = self.spec();
        let mut report = Outcome::default();
        let tool = rt.tool.spec();
        let plan: Vec<_> = task
            .0
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(spec.max_steps.saturating_add(1))
            .collect();
        report.trace.push(json!({"plan":plan}));
        report.partial = plan.len() > spec.max_steps;
        let ctx = ToolCtx { grant: spec.grant };
        for q in plan.into_iter().take(spec.max_steps) {
            let mut answer = None;
            let mut query = q.to_string();
            for attempt in 0..2 {
                let remaining =
                    Duration::from_millis(spec.budget.ms).saturating_sub(start.elapsed());
                if spec.tool != tool.name
                    || spec.grant != tool.capability
                    || remaining.is_zero()
                    || tool.reserve.requests
                        > spec.budget.requests.saturating_sub(report.cost.requests)
                    || tool.reserve.tokens > spec.budget.tokens.saturating_sub(report.cost.tokens)
                {
                    report.partial = true;
                    report.trace.push(json!({"stop":"permission or budget"}));
                    break;
                }
                report.cost.requests += tool.reserve.requests;
                report.cost.tokens += tool.reserve.tokens;
                let args = json!({"question":query});
                report.trace.push(json!({"tool":tool.name,"args":args}));
                let Ok(res) = tokio::time::timeout(
                    remaining.min(Duration::from_millis(tool.reserve.ms)),
                    rt.tool.call(args, &ctx),
                )
                .await
                else {
                    report.partial = true;
                    report.trace.push(json!({"stop":"timeout"}));
                    break;
                };
                report.trace.push(json!({"result":res}));
                let parsed = serde_json::from_value::<Answer>(res.data).ok();
                let weak = parsed
                    .as_ref()
                    .is_some_and(|a| a.status == Status::LowConfidence || a.confidence < 0.5);
                if res.status == ToolStatus::LowConfidence || (res.status == ToolStatus::Ok && weak)
                {
                    if attempt == 0 {
                        query = q
                            .trim_end_matches('?')
                            .split_whitespace()
                            .filter(|w| {
                                !matches!(
                                    w.to_lowercase().as_str(),
                                    "how" | "what" | "is" | "do" | "i"
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        if !query.is_empty() && query != q {
                            report.trace.push(json!({"decision":"rewrite"}));
                            continue;
                        }
                    }
                } else if res.status == ToolStatus::Ok {
                    answer = parsed.filter(|a| {
                        a.status == Status::Ok
                            && !a.text.trim().is_empty()
                            && (0.5..=1.).contains(&a.confidence)
                            && a.citations.iter().any(|c| {
                                c.passage_ref > 0
                                    && !c.title.is_empty()
                                    && c.quote.contains(&a.text)
                            })
                    });
                }
                break;
            }
            report
                .trace
                .push(json!({"decision":if answer.is_some(){"keep"}else{"unknown"}}));
            report.answers.push(answer);
        }
        if !report.partial {
            report.confidence = report
                .answers
                .iter()
                .map(|a| a.as_ref().map_or(0., |v| v.confidence))
                .reduce(f32::min)
                .unwrap_or(0.);
        }
        report.cost.ms = ae_types::duration_ms(start.elapsed());
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake;
    #[async_trait]
    impl Tool for Fake {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: "ask",
                description: "test",
                schema: Value::Null,
                capability: Capability::CorpusRead,
                reserve: Cost {
                    requests: 1,
                    tokens: 0,
                    ms: 100,
                },
            }
        }
        async fn call(&self, args: Value, _: &ToolCtx) -> ToolResult {
            let mut a = ae_types::not_found_answer(vec![], Default::default());
            let status = match args["question"].as_str() {
                Some("What is Java?") => ToolStatus::LowConfidence,
                Some("Java") | Some("uncited") => {
                    a.text = "A language".into();
                    a.status = Status::Ok;
                    a.confidence = 0.9;
                    if args["question"] == "Java" {
                        a.citations.push(ae_types::Citation {
                            passage_ref: 1,
                            title: "Java".into(),
                            url: "local".into(),
                            quote: a.text.clone(),
                        });
                    }
                    ToolStatus::Ok
                }
                _ => ToolStatus::NotFound,
            };
            ToolResult {
                status,
                data: json!(a),
                cost: self.spec().reserve,
            }
        }
    }
    #[tokio::test]
    async fn one_rewrite_then_only_cited_answers() {
        let planner = Planner(AgentSpec {
            name: "test",
            goal: "test",
            tool: "ask",
            grant: Capability::CorpusRead,
            max_steps: 5,
            budget: Cost {
                requests: 4,
                tokens: 0,
                ms: 500,
            },
        });
        let r = planner
            .run(
                Task("What is Java?\nmissing\nuncited\nJava".into()),
                &Runtime { tool: &Fake },
            )
            .await;
        assert_eq!(r.cost.requests, 4);
        assert!(r.partial);
        assert_eq!(r.confidence, 0.);
        assert!(r.answers[0].is_some());
        assert!(r.answers[1..].iter().all(Option::is_none));
    }
}
