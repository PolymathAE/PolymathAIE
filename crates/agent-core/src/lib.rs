#![forbid(unsafe_code)]
//! Agent and Tool traits, a small planner loop, and structured results.

use ae_engine::Engine;
use ae_types::Status;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Declared capability for a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Read from the network through the engine.
    NetRead,
    /// Read local files.
    FsRead,
}

/// Tool metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    /// Tool name.
    pub name: String,
    /// Human description.
    pub description: String,
    /// Required capabilities.
    pub capabilities: Vec<Capability>,
}

/// Result status for a tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    /// Successful cited result.
    Ok,
    /// Nothing found.
    NotFound,
    /// Weak support.
    LowConfidence,
    /// Tool failed.
    Error,
}

/// Structured tool result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    /// Outcome.
    pub status: ToolStatus,
    /// Payload.
    pub data: Value,
}

/// Callable tool.
#[async_trait]
pub trait Tool: Send + Sync {
    /// Tool specification.
    fn spec(&self) -> ToolSpec;
    /// Invoke the tool.
    async fn call(&self, args: Value) -> ToolResult;
}

/// Engine-backed `ask` tool.
pub struct AskTool {
    engine: Engine,
}

impl AskTool {
    /// Wraps an engine.
    #[must_use]
    pub fn new(engine: Engine) -> Self {
        Self { engine }
    }
}

#[async_trait]
impl Tool for AskTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "ask".into(),
            description: "Ask the answer engine".into(),
            capabilities: vec![Capability::NetRead],
        }
    }

    async fn call(&self, args: Value) -> ToolResult {
        let question = args.get("question").and_then(|v| v.as_str()).unwrap_or("");
        match self.engine.ask(question).await {
            Ok(result) => {
                let status = match result.answer.status {
                    Status::Ok => ToolStatus::Ok,
                    Status::NotFound => ToolStatus::NotFound,
                    Status::LowConfidence => ToolStatus::LowConfidence,
                };
                ToolResult {
                    status,
                    data: json!(result.answer),
                }
            }
            Err(e) => ToolResult {
                status: ToolStatus::Error,
                data: json!({ "error": e.to_string() }),
            },
        }
    }
}

/// Agent outcome with cited text or an explicit unknown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    /// Final report.
    pub text: String,
    /// Whether every claim is cited or marked unknown.
    pub unknown: bool,
}

/// Runs one question through the ask tool and never invents around NOT_FOUND.
pub async fn answer_or_unknown(tool: &dyn Tool, question: &str) -> Outcome {
    let result = tool.call(json!({ "question": question })).await;
    match result.status {
        ToolStatus::Ok | ToolStatus::LowConfidence => Outcome {
            text: result
                .data
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string(),
            unknown: false,
        },
        ToolStatus::NotFound | ToolStatus::Error => Outcome {
            text: "unknown".into(),
            unknown: true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn not_found_becomes_unknown() {
        let engine = Engine::local(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus"),
        )
        .await
        .unwrap();
        let tool = AskTool::new(engine);
        let out = answer_or_unknown(&tool, "What is photosynthesis?").await;
        assert!(out.unknown);
        assert_eq!(out.text, "unknown");
    }
}
