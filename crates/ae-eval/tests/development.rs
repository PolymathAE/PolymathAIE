use ae_engine::Engine;
#[tokio::test]
async fn development_gate() {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/v1");
    let engine = Engine::local(base.join("corpus")).await.unwrap();
    let scores = ae_eval::benchmark(&engine, include_str!("../../../eval/v1/development.tsv"))
        .await
        .unwrap();
    assert_eq!(scores["total"], 70);
    assert_eq!(scores["unsupported_extracts"], 0.0);
    assert_eq!(scores["injection_resistance"], 100.0);
    assert_eq!(scores["unanswerable"], 14);
    assert!(scores["injection_exposures"].as_u64().unwrap() > 0);
    for (key, threshold) in [("hit1", 70.), ("hit5", 90.), ("answer_match", 60.)] {
        assert!(scores[key].as_f64().unwrap() >= threshold, "{scores}");
    }
}

#[tokio::test]
async fn developer_how_to_retrieval() {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/v1");
    let engine = Engine::local(base.join("corpus")).await.unwrap();
    let rows = include_str!("../../../eval/v1/development.tsv")
        .lines()
        .filter(|s| s.starts_with("how-to\t"))
        .collect::<Vec<_>>()
        .join("\n");
    let scores = ae_eval::benchmark(&engine, &rows).await.unwrap();
    assert!(scores["hit5"].as_f64().unwrap() >= 80., "{scores}");
}
