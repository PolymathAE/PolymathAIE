#![forbid(unsafe_code)]
//! Explicit model performance probe. No downloads.
use ae_types::{Passage, PassageKind, Query, QuestionType, Scored};
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::var_os("AE_EMBED_DIR").ok_or("set AE_EMBED_DIR")?;
    let model = ae_embed::MiniLm::load(path.into()).await?;
    let mut entries = std::fs::read_dir("eval/v1/corpus")?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|v| v.path());
    let mut items = Vec::new();
    for (i, entry) in entries.iter().cycle().take(50).enumerate() {
        let text = std::fs::read_to_string(entry.path())?;
        items.push(Scored {
            score: 50. - i as f32,
            passage: Passage {
                id: i.to_string(),
                doc_title: entry.file_name().to_string_lossy().into_owned(),
                url: String::new(),
                source: "local".into(),
                text: format!("Record {i}. {text}"),
                index: i as u32,
                heading: None,
                kind: PassageKind::Prose,
                prior: 1.,
            },
        });
    }
    assert_eq!(items.len(), 50);
    let q = Query {
        raw: "Who founded the archive?".into(),
        keywords: vec![],
        qtype: QuestionType::Fact,
        entities: vec![],
        rewrites: vec![],
        search_query: String::new(),
    };
    for kind in ["uncached", "cached"] {
        let t = std::time::Instant::now();
        let ranked = model.try_rerank(items.clone(), &q, 5).await?;
        assert_eq!(ranked.len(), 5);
        println!("{kind} 50 passages: {} ms", t.elapsed().as_millis());
    }
    Ok(())
}
