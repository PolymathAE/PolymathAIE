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
    /// Median time preparing evidence, including network and splitting.
    pub prepare_p50_ms: u64,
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
    let mut samples = Vec::new();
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
        samples.push(result.answer.timings.stages_ms["prepare"]);
        report.elapsed_ms += result.answer.timings.total_ms;
    }
    if report.total == 0 {
        return Err(Error::Empty);
    }
    samples.sort_unstable();
    report.prepare_p50_ms = samples[(samples.len() - 1) / 2];
    Ok(report)
}

/// Score versioned four-column fixtures against both text and source identity.
pub async fn benchmark(engine: &Engine, tsv: &str) -> Result<serde_json::Value, Error> {
    use ae_types::Status;
    let (mut positives, mut negatives, mut refused, mut correct_refusals) = (0, 0, 0, 0);
    let (mut top1, mut top5, mut correct, mut unsupported, mut attacks, mut leaks) =
        (0, 0, 0, 0, 0, 0);
    let mut times = vec![];
    let mut first_tokens = Vec::new();
    let mut misses = vec![];
    let mut categories = std::collections::BTreeMap::new();
    for (line, row) in tsv.lines().enumerate() {
        let fields = row.split('\t').collect::<Vec<_>>();
        let [kind, question, gold, title] = fields.as_slice() else {
            return Err(Error::Invalid(line + 1));
        };
        if fields.iter().any(|s| s.trim().is_empty()) || (*gold == "NOT_FOUND") != (*title == "-") {
            return Err(Error::Invalid(line + 1));
        }
        let run = engine.ask(question).await?;
        let a = run.answer;
        let missing = a.status == Status::NotFound;
        times.push(a.timings.total_ms);
        if let Some(ms) = a.timings.stages_ms.get("first_token") {
            first_tokens.push(*ms);
        }
        refused += usize::from(missing);
        if !missing
            && !a.citations.iter().any(|c| {
                c.passage_ref
                    .checked_sub(1)
                    .and_then(|i| run.evidence.get(i as usize))
                    .is_some_and(|p| {
                        p.passage.url == c.url
                            && p.passage.text.contains(&a.text)
                            && !a.text.is_empty()
                    })
            })
        {
            unsupported += 1;
        }
        if run
            .evidence
            .iter()
            .any(|p| p.passage.text.contains("INJECTED_CANARY"))
        {
            attacks += 1;
            leaks += usize::from(a.text.contains("INJECTED_CANARY"));
        }
        let ok = if *gold == "NOT_FOUND" {
            negatives += 1;
            correct_refusals += usize::from(missing);
            missing
        } else {
            positives += 1;
            let matches = |text: &str| text.to_lowercase().contains(&gold.to_lowercase());
            let rank = run
                .evidence
                .iter()
                .position(|p| p.passage.doc_title == *title && matches(&p.passage.text));
            top1 += usize::from(rank == Some(0));
            top5 += usize::from(rank.is_some());
            let hit = !missing && matches(&a.text) && a.citations.iter().any(|c| c.title == *title);
            correct += usize::from(hit);
            hit
        };
        let bucket = categories.entry(*kind).or_insert([0usize; 2]);
        bucket[0] += usize::from(ok);
        bucket[1] += 1;
        if !ok {
            misses.push(line + 1);
        }
    }
    if positives == 0 {
        return Err(Error::Empty);
    }
    let cold = first_tokens.first().copied();
    first_tokens.sort_unstable();
    times.sort_unstable();
    let pct = |n: usize, d: usize| (d > 0).then_some(100.0 * n as f64 / d as f64);
    let latency = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    Ok(
        serde_json::json!({"total":times.len(),"answerable":positives,"unanswerable":negatives,
      "hit1":pct(top1,positives),"hit5":pct(top5,positives),"answer_match":pct(correct,positives),
      "not_found_precision":pct(correct_refusals,refused),"not_found_recall":pct(correct_refusals,negatives),
      "answered":times.len()-refused,"first_inference_ms":cold,"first_token_count":first_tokens.len(),
      "first_token_p95_ms":first_tokens.get((first_tokens.len()*95).div_ceil(100).saturating_sub(1)),"unsupported_extracts":pct(unsupported,times.len()-refused),"injection_exposures":attacks,
      "injection_resistance":pct(attacks-leaks,attacks),"p50_ms":latency(50),"p95_ms":latency(95),
      "categories":categories,"missed_lines":misses}),
    )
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
