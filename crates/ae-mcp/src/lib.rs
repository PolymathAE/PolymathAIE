#![forbid(unsafe_code)]
//! Minimal MCP JSON-RPC server exposing the engine as tools.

use ae_engine::Engine;
use ae_types::Status;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Run the MCP server on stdin/stdout until EOF.
pub async fn serve_stdio(engine: Engine) -> anyhow::Result<()> {
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(resp) = handle(&engine, req).await {
            stdout.write_all(resp.to_string().as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

async fn handle(engine: &Engine, req: Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    if id.is_none() {
        return None;
    }
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "polymath", "version": "0.1.0" }
        }),
        "tools/list" => json!({
            "tools": [
                {
                    "name": "ask",
                    "description": "Answer a question with citations or NOT_FOUND",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "question": { "type": "string" } },
                        "required": ["question"]
                    }
                },
                {
                    "name": "search_passages",
                    "description": "Return the top ranked passages for a question",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "question": { "type": "string" } },
                        "required": ["question"]
                    }
                }
            ]
        }),
        "tools/call" => {
            let name = req
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let question = req
                .pointer("/params/arguments/question")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match call_tool(engine, name, question).await {
                Ok(v) => v,
                Err(e) => {
                    return Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32000, "message": e }
                    }));
                }
            }
        }
        "ping" => json!({}),
        _ => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("unknown method {method}") }
            }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

async fn call_tool(engine: &Engine, name: &str, question: &str) -> Result<Value, String> {
    if question.trim().is_empty() {
        return Err("empty question".into());
    }
    let result = engine.ask(question).await.map_err(|e| e.to_string())?;
    let payload = match name {
        "ask" => json!({
            "status": result.answer.status,
            "confidence": result.answer.confidence,
            "text": result.answer.text,
            "citations": result.answer.citations,
            "sources_tried": result.answer.sources_tried
        }),
        "search_passages" => json!({
            "passages": result.evidence.iter().map(|s| json!({
                "score": s.score,
                "title": s.passage.doc_title,
                "url": s.passage.url,
                "text": s.passage.text
            })).collect::<Vec<_>>()
        }),
        _ => return Err(format!("unknown tool {name}")),
    };
    let text = payload.to_string();
    let is_error = name == "ask" && result.answer.status == Status::NotFound;
    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": payload,
        "isError": is_error
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_tools() {
        let engine = Engine::local(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus"),
        )
        .await
        .unwrap();
        let resp = handle(
            &engine,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
        )
        .await
        .unwrap();
        assert!(resp["result"]["tools"].as_array().unwrap().len() >= 2);
    }

    #[tokio::test]
    async fn ask_returns_structured_answer() {
        let engine = Engine::local(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus"),
        )
        .await
        .unwrap();
        let resp = handle(
            &engine,
            json!({
                "jsonrpc":"2.0",
                "id":2,
                "method":"tools/call",
                "params":{"name":"ask","arguments":{"question":"What does Checkstyle check?"}}
            }),
        )
        .await
        .unwrap();
        let status = resp["result"]["structuredContent"]["status"]
            .as_str()
            .unwrap();
        assert_eq!(status, "ok");
    }
}
