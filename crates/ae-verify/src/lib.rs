#![forbid(unsafe_code)]
//! Claim support checking against cited evidence.

use ae_text::tokens;
use ae_types::{clamp_confidence, Answer, Scored, Status, Verifier};
use std::collections::HashSet;

/// Lexical verifier used after extractive or LLM reading.
#[derive(Debug, Default, Clone, Copy)]
pub struct LexicalVerifier;

impl LexicalVerifier {
    /// Creates a new verifier.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

fn not_found(mut answer: Answer) -> Answer {
    answer.text = "NOT_FOUND".to_string();
    answer.citations.clear();
    answer.status = Status::NotFound;
    answer.confidence = 0.0;
    answer
}

fn weaken(mut answer: Answer) -> Answer {
    answer.status = Status::LowConfidence;
    answer.confidence = clamp_confidence(answer.confidence.min(0.35));
    answer
}

fn digit_claims(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|t| t.len() >= 2)
        .map(ToOwned::to_owned)
        .collect()
}

impl Verifier for LexicalVerifier {
    fn verify(&self, answer: Answer, evidence: &[Scored]) -> Answer {
        if answer.status == Status::NotFound {
            return answer;
        }
        if answer.citations.is_empty() || evidence.is_empty() {
            return not_found(answer);
        }

        let evidence_blob = evidence
            .iter()
            .map(|s| s.passage.text.to_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
        for claim in digit_claims(&answer.text) {
            if !evidence_blob.contains(&claim) {
                return weaken(answer);
            }
        }

        let answer_toks: HashSet<String> = tokens(&answer.text).into_iter().collect();
        let mut supported = 0usize;
        for citation in &answer.citations {
            let idx = citation.passage_ref.saturating_sub(1) as usize;
            let Some(scored) = evidence.get(idx) else {
                return not_found(answer);
            };
            let passage_lower = scored.passage.text.to_lowercase();
            if !answer.text.trim().is_empty()
                && passage_lower.contains(&answer.text.trim().to_lowercase())
            {
                supported += 1;
                continue;
            }
            if answer_toks.is_empty() {
                supported += 1;
                continue;
            }
            let cite_toks: HashSet<String> = tokens(&scored.passage.text).into_iter().collect();
            let overlap = answer_toks
                .iter()
                .filter(|t| cite_toks.contains(*t))
                .count();
            if overlap * 2 >= answer_toks.len().min(6) {
                supported += 1;
            }
        }
        if supported == 0 {
            return weaken(answer);
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_types::{Citation, Passage, PassageKind, Timings};

    fn evidence(text: &str) -> Vec<Scored> {
        vec![Scored {
            score: 1.0,
            passage: Passage {
                id: "p0".into(),
                doc_title: "Doc".into(),
                url: "https://example.test/doc".into(),
                text: text.into(),
                source: "local".into(),
                index: 0,
                kind: PassageKind::Prose,
                heading: None,
                prior: 1.0,
            },
        }]
    }

    fn answer(text: &str) -> Answer {
        Answer {
            text: text.into(),
            citations: vec![Citation {
                passage_ref: 1,
                url: "https://example.test/doc".into(),
                title: "Doc".into(),
                quote: text.into(),
            }],
            status: Status::Ok,
            confidence: 0.8,
            sources_tried: vec!["local".into()],
            timings: Timings::default(),
        }
    }

    #[test]
    fn keeps_supported_extractive_span() {
        let ev = evidence("Virtual threads were finalized in Java 21.");
        let out = LexicalVerifier.verify(answer("Java 21"), &ev);
        assert_eq!(out.status, Status::Ok);
        assert!(!out.citations.is_empty());
    }

    #[test]
    fn weakens_unsupported_year() {
        let ev = evidence("Virtual threads were finalized in Java 21.");
        let out = LexicalVerifier.verify(answer("Java 17"), &ev);
        assert_eq!(out.status, Status::LowConfidence);
    }

    #[test]
    fn rejects_missing_citation_target() {
        let ev = evidence("Maven uses pom.xml.");
        let mut ans = answer("pom.xml");
        ans.citations[0].passage_ref = 9;
        let out = LexicalVerifier.verify(ans, &ev);
        assert_eq!(out.status, Status::NotFound);
    }
}
