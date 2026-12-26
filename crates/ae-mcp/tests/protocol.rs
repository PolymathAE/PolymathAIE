use ae_engine::Engine;
use ae_mcp::Session;
use serde_json::json;

#[tokio::test]
async fn structured_answers_and_local_isolation() {
    let engine =
        Engine::local(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus"))
            .await
            .unwrap();
    let mut s = Session::new(engine, true);
    let call = |name: &str, args: serde_json::Value| json!({"id":2,"jsonrpc":"2.0","method":"tools/call","params":{"name":name,"arguments":args}});
    let ask = call("ask", json!({"question":"What is Maven?"}));
    assert_eq!(
        s.respond(ask.clone()).await.unwrap()["error"]["code"],
        -32002
    );
    s.respond(json!({"id":1,"jsonrpc":"2.0","method":"initialize"}))
        .await
        .unwrap();
    assert!(s
        .respond(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await
        .is_none());
    let result = s.respond(ask).await.unwrap();
    let data = &result["result"]["structuredContent"];
    assert_eq!(data["status"], "ok");
    assert!(data["confidence"].as_f64().unwrap() > 0.);
    assert_eq!(data["citations"][0]["url"], "");
    assert_eq!(data["sources_tried"], json!(["local"]));
    for invalid in [
        call("fetch_url", json!({"url":"https://example.com"})),
        call("search_passages", json!({"question":"a","k":6})),
    ] {
        assert_eq!(s.respond(invalid).await.unwrap()["error"]["code"], -32602);
    }
}
