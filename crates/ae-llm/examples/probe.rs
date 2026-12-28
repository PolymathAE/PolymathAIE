#![forbid(unsafe_code)]
//! Exercise raw decoding on a fixed, non-user prompt. No network access.
use ae_types::{GenParams, LlmBackend, Prompt, TokenSink};
use std::time::Instant;
struct Meter {
    start: Instant,
    first: Option<u128>,
    text: String,
}
impl TokenSink for Meter {
    fn push(&mut self, chunk: &str) {
        if !chunk.is_empty() {
            self.first
                .get_or_insert_with(|| self.start.elapsed().as_millis());
        }
        self.text.push_str(chunk);
    }
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let id = std::env::args().nth(1).ok_or("pass a model identifier")?;
    let begin = Instant::now();
    let model = ae_llm::CpuModel::load(&id).await?;
    let load = begin.elapsed().as_millis();
    for _ in 0..2 {
        let mut sink = Meter {
            start: Instant::now(),
            first: None,
            text: String::new(),
        };
        let p = Prompt {
            system: "Answer using only the numbered evidence. Cite as [n].".into(),
            user: "[1] The Meadow archive opened in 1976.\nWhen did the Meadow archive open?"
                .into(),
        };
        model
            .generate(
                &p,
                &GenParams {
                    temperature: 0.,
                    max_tokens: Some(20),
                },
                &mut sink,
            )
            .await?;
        let first = sink.first.ok_or("no output")?;
        println!(
            "{}",
            serde_json::json!({"model":id,"load_ms":load,"first_ms":first,"total_ms":sink.start.elapsed().as_millis(),"chunks_text":sink.text})
        );
    }
    Ok(())
}
