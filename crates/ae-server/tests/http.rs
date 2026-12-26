//! Exercise the actual loopback transport without any external network calls.
use ae_engine::Engine;
use ae_types::{Answer, Status};
use reqwest::{Client, StatusCode};
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn embedded_assets_and_answer_protocol() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let engine =
        Engine::local(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus"))
            .await
            .unwrap();
    let task = tokio::spawn(ae_server::serve(listener, engine));
    let http = Client::builder().no_proxy().build().unwrap();
    for route in [
        "/",
        "/app.js",
        "/landscape.js",
        "/style.css",
        "/favicon.svg",
        "/healthz",
        "/v1/library",
    ] {
        let response = http.get(format!("{base}{route}")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert!(!response.bytes().await.unwrap().is_empty());
    }
    for (key, value) in [
        ("Origin", "https://other.example"),
        ("Host", "other.example"),
        ("Sec-Fetch-Site", "cross-site"),
    ] {
        let response = http
            .get(format!("{base}/v1/library"))
            .header(key, value)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let url = format!("{base}/v1/ask");
    // The first file is junit.txt. A query scoped to it cannot cite Maven.
    let scoped: Answer = http
        .post(&url)
        .json(&json!({"question":"Maven", "document":0}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(scoped.status, Status::NotFound);
    let invalid_id = http
        .post(&url)
        .json(&json!({"question":"Maven", "document":99}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_id.status(), StatusCode::BAD_REQUEST);
    for invalid in ["   ".to_string(), "x".repeat(4097)] {
        let response = http
            .post(&url)
            .json(&json!({"question":invalid}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    for (question, expected) in [
        ("What does Checkstyle check?", Status::Ok),
        ("What is photosynthesis?", Status::NotFound),
    ] {
        let answer: Answer = http
            .post(&url)
            .json(&json!({"question":question}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(answer.status, expected);
        let response = http
            .get(format!("{url}/stream"))
            .query(&[("question", question)])
            .send()
            .await
            .unwrap();
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        let body = response.text().await.unwrap();
        assert!(!body.contains("file://"));
        let mut events = body.trim().split("\n\n").collect::<Vec<_>>();
        let frame = events
            .pop()
            .unwrap()
            .strip_prefix("event: final\ndata: ")
            .unwrap();
        let streamed: Answer = serde_json::from_str(frame).unwrap();
        assert_eq!(answer.text, streamed.text);
        assert_eq!(answer.citations, streamed.citations);
        if expected == Status::Ok {
            let text: String = events
                .iter()
                .map(|s| {
                    serde_json::from_str::<String>(s.strip_prefix("event: token\ndata: ").unwrap())
                        .unwrap()
                })
                .collect();
            assert_eq!(text, answer.text);
            assert!(answer.citations[0].quote.contains(&answer.text));
        } else {
            assert!(events.is_empty());
            assert!(streamed.citations.is_empty());
        }
    }
    task.abort();
}
