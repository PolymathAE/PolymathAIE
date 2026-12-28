#![forbid(unsafe_code)]
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "eval/v1/development.tsv".into());
    let engine = ae_engine::Engine::local("eval/v1/corpus".into()).await?;
    #[cfg(feature = "embed")]
    let engine = if let Some(dir) = std::env::var_os("AE_EMBED_DIR") {
        engine.with_embeddings(dir.into()).await?
    } else {
        engine
    };
    #[cfg(feature = "llm")]
    let engine = if let Ok(id) = std::env::var("AE_MODEL") {
        engine.with_model(&id).await?
    } else {
        engine
    };
    let data = tokio::fs::read_to_string(path).await?;
    let report = ae_eval::benchmark(&engine, &data).await?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    for (key, threshold) in [("hit1", 70.), ("hit5", 90.), ("answer_match", 60.)] {
        if report[key].as_f64().unwrap_or_default() < threshold {
            return Err(format!("{key} below {threshold}%").into());
        }
    }
    Ok(())
}
