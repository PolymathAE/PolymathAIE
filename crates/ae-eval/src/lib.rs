#![forbid(unsafe_code)]
//! Evaluate retrieval and extractive answers on question/answer TSV files.
use ae_engine::Engine;
use std::time::Duration;

/// Aggregate counts, not percentages.
#[derive(Default, Debug, serde::Serialize)]
pub struct Report {
    /// Number of questions.
    pub total: usize,
    /// First passage contains an accepted answer.
    pub hit1: usize,
    /// A top-five passage contains an accepted answer.
    pub hit5: usize,
    /// Final cited answer contains an accepted answer.
    pub matched: usize,
    /// Total processing time, excluding delays.
    pub elapsed_ms: u64,
}

/// Dataset or execution failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Incorrect TSV syntax.
    #[error("invalid TSV record at line {0}")]
    Invalid(usize),
    /// Dataset missing questions.
    #[error("empty dataset")]
    Empty,
    /// Pipeline failure.
    #[error(transparent)]
    Engine(#[from] ae_engine::Error),
}

/// Score answerable questions against case-insensitive, pipe-delimited alternatives.
pub async fn evaluate(engine: &Engine, tsv: &str, delay: Duration) -> Result<Report, Error> {
    let mut report = Report::default();
    for (i, line) in tsv.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let (question, expected) = line.split_once('\t').ok_or(Error::Invalid(i + 1))?;
        let terms: Vec<_> = expected
            .split('|')
            .map(|t| t.trim().to_lowercase())
            .collect();
        if question.trim().is_empty() || terms.iter().any(String::is_empty) {
            return Err(Error::Invalid(i + 1));
        }
        if report.total > 0 && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let result = engine.ask(question).await?;
        let matches = |text: &str| {
            let lower = text.to_lowercase();
            terms.iter().any(|term| lower.contains(term))
        };
        let rank = result
            .evidence
            .iter()
            .position(|s| matches(&s.passage.text));
        report.total += 1;
        report.hit1 += usize::from(rank == Some(0));
        report.hit5 += usize::from(rank.is_some());
        report.matched +=
            usize::from(!result.answer.citations.is_empty() && matches(&result.answer.text));
        report.elapsed_ms += result.answer.timings.total_ms;
    }
    if report.total == 0 {
        return Err(Error::Empty);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn offline_parity() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus");
        let engine = Engine::local(dir).await.unwrap();
        let report = evaluate(
            &engine,
            include_str!("../../../eval/questions-offline.tsv"),
            Duration::ZERO,
        )
        .await
        .unwrap();
        assert_eq!(
            (report.total, report.hit1, report.hit5, report.matched),
            (6, 6, 6, 6)
        );
        let missing = engine.ask("What is photosynthesis?").await.unwrap().answer;
        assert_eq!(missing.status, ae_types::Status::NotFound);
        assert!(missing.citations.is_empty());
    }
}
