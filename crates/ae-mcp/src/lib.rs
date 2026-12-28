#![forbid(unsafe_code)]
//! Line-delimited MCP tools for trusted local clients. No model or network required.
use ae_engine::Engine;
use serde_json::{json, Value};

/// An isolated MCP session. URL reads need separate permission.
pub struct Session {
    engine: Engine,
    allow_fetch: bool,
    initialized: bool,
}
fn schema(name: &str, description: &str, arg: &str) -> Value {
    let mut properties = json!({(arg):{"type":"string","minLength":1,"maxLength":4096}});
    if name == "search_passages" {
        properties["k"] = json!({"type":"integer","minimum":1,"maximum":5});
    }
    json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":[arg],"additionalProperties":false},
        "outputSchema":{"type":"object","properties":{"status":{"type":"string"},"confidence":{"type":"number"},"citations":{"type":"array"},"sources_tried":{"type":"array"}},"required":["status","confidence","citations","sources_tried"]}})
}

impl Session {
    /// Create an uninitialized session. Local mode never allows URL reads.
    pub fn new(engine: Engine, allow_fetch: bool) -> Self {
        Self {
            allow_fetch: allow_fetch && engine.source() != "local",
            engine,
            initialized: false,
        }
    }
    /// Respond to a JSON-RPC request. Notifications have no response.
    pub async fn respond(&mut self, req: Value) -> Option<Value> {
        let id = &req["id"];
        let error = |code: i32, message: &str| {
            Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
        };
        if req["jsonrpc"] != "2.0" || !req["method"].is_string() {
            return error(-32600, "Invalid request");
        }
        req.get("id")?;
        let method = req["method"].as_str()?;
        let result = match method {
            "initialize" => {
                self.initialized = true;
                json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"polymath","version":env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            _ if !self.initialized => return error(-32002, "Initialize first"),
            "tools/list" => {
                let mut tools = vec![
                    schema("ask", "Answer with citations or not_found.", "question"),
                    schema(
                        "search_passages",
                        "Return up to five ranked excerpts.",
                        "question",
                    ),
                ];
                if self.allow_fetch {
                    tools.push(schema(
                        "fetch_url",
                        "Read untrusted public web content with limits.",
                        "url",
                    ));
                }
                json!({"tools":tools})
            }
            "tools/call" => {
                let params = &req["params"];
                let name = params["name"].as_str().unwrap_or_default();
                let args = &params["arguments"];
                let key = match name {
                    "ask" | "search_passages" => "question",
                    "fetch_url" if self.allow_fetch => "url",
                    _ => return error(-32602, "Unknown or disabled tool"),
                };
                let Some(input) = args[key]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 4096)
                else {
                    return error(-32602, "Invalid argument");
                };
                let k = match args.get("k") {
                    None => 5,
                    Some(v) if name == "search_passages" => v.as_u64().unwrap_or_default(),
                    _ => 0,
                };
                if !(1..=5).contains(&k) || args.as_object()?.keys().any(|x| x != key && x != "k") {
                    return error(-32602, "Invalid parameters");
                }
                match self.call(name, input, k as usize).await {
                    Ok(data) => {
                        json!({"isError":false,"content":[{"type":"text","text":data.to_string()}],"structuredContent":data})
                    }
                    Err(_) => {
                        json!({"isError":true,"content":[{"type":"text","text":"Source unavailable or denied"}]})
                    }
                }
            }
            _ => return error(-32601, "Method not found"),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }

    async fn call(&self, name: &str, input: &str, k: usize) -> Result<Value, ae_engine::Error> {
        if name == "fetch_url" {
            let r = self.engine.fetch_url(input).await?;
            return Ok(
                json!({"status":"ok","confidence":0.0,"sources_tried":["web"],"citations":[{"url":r.url}],"http_status":r.status,"content_type":r.content_type,"text":String::from_utf8_lossy(&r.body)}),
            );
        }
        let mut result = self.engine.ask(input).await?;
        if self.engine.source() == "local" {
            for c in &mut result.answer.citations {
                c.url.clear();
            }
            for p in &mut result.evidence {
                p.passage.url.clear();
                p.passage.id = format!("{}#{}", p.passage.doc_title, p.passage.index);
            }
        }
        if name == "ask" {
            return Ok(json!(result.answer));
        }
        result.evidence.truncate(k);
        let citations=result.evidence.iter().enumerate().map(|(i,s)|json!({"passage_ref":i+1,"url":s.passage.url,"title":s.passage.doc_title,"quote":s.passage.text})).collect::<Vec<_>>();
        Ok(
            json!({"status":if citations.is_empty(){"not_found"}else{"ok"},"confidence":result.answer.confidence,"citations":citations,"sources_tried":result.answer.sources_tried,"passages":result.evidence}),
        )
    }
}
