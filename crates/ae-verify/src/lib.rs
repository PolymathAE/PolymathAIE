#![forbid(unsafe_code)]
//! Sentence-level support checks for cited answers. Generated claims have to
//! match an entire evidence sentence, including names, numeric values and negation.
use ae_types::{not_found_answer, Answer, Scored, Status, Verifier};

/// A conservative verifier for the prompt's verbatim quotation contract.
#[derive(Default)]
pub struct Grounded;
const MIN_COSINE: f32 = 0.35;

fn sentences(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        if c == '\n'
            || (matches!(c, '.' | '?' | '!') && text[end..].starts_with(char::is_whitespace))
        {
            let s = text[start..end].trim();
            if !s.is_empty() {
                pieces.push(s);
            }
            start = end;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

fn supports(claim: &str, source: &str) -> bool {
    let terms = ae_text::tokens(claim);
    if terms.is_empty() {
        return false;
    }
    let words = ae_text::tokens(source);
    if !terms.iter().all(|t| words.contains(t)) {
        return false;
    }
    // Exact, ordered agreement prevents support via a bag of unrelated words.
    // Keep decimal points, filenames, number signs, case and punctuation.
    sentences(source).iter().any(|s| {
        s.trim_end_matches('.')
            .split_whitespace()
            .eq(claim.trim_end_matches('.').split_whitespace())
    })
}
impl Grounded {
    /// Require an optional semantic check in addition to lexical evidence.
    /// The caller must perform CPU-heavy checks on a blocking worker.
    pub fn verify_with(
        &self,
        mut a: Answer,
        evidence: &[Scored],
        mut cosine: impl FnMut(&str, &Scored) -> Option<f32>,
    ) -> Answer {
        if a.status == Status::NotFound {
            return not_found_answer(a.sources_tried, a.timings);
        }
        let claims = sentences(&a.text);
        let mut kept = Vec::new();
        let mut used = Vec::new();
        for claim in &claims {
            for cite in &a.citations {
                let Some(p) = cite
                    .passage_ref
                    .checked_sub(1)
                    .and_then(|i| evidence.get(i as usize))
                else {
                    continue;
                };
                if cite.url != p.passage.url
                    || cite.title != p.passage.doc_title
                    || cite.quote.is_empty()
                    || !p.passage.text.contains(&cite.quote)
                    || !supports(claim, &cite.quote)
                    || !supports(claim, &p.passage.text)
                {
                    continue;
                }
                if cosine(claim, p).is_some_and(|s| !s.is_finite() || s < MIN_COSINE) {
                    continue;
                }
                if !used
                    .iter()
                    .any(|c: &ae_types::Citation| c.passage_ref == cite.passage_ref)
                {
                    used.push(cite.clone());
                }
                kept.push(*claim);
                break;
            }
        }
        if kept.is_empty() {
            return not_found_answer(a.sources_tried, a.timings);
        }
        if kept.len() != claims.len() {
            a.status = Status::LowConfidence;
            a.confidence = a.confidence.min(0.49) * (kept.len() as f32 / claims.len() as f32);
            a.text = kept.join(" ");
        }
        a.citations = used;
        a
    }
}
impl Verifier for Grounded {
    fn verify(&self, a: Answer, evidence: &[Scored]) -> Answer {
        self.verify_with(a, evidence, |_, _| None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_types::{Citation, Passage, PassageKind};
    fn case(text: &str) -> (Answer, Vec<Scored>) {
        let doc =
            "Ada opened the lab in 1985. The rate was 3.5 percent. This change was not approved.";
        let p = Passage {
            id: "doc".into(),
            source: "local".into(),
            doc_title: "History".into(),
            text: doc.into(),
            url: "local".into(),
            kind: PassageKind::Prose,
            heading: None,
            prior: 1.,
            index: 0,
        };
        let cite = Citation {
            title: p.doc_title.clone(),
            url: p.url.clone(),
            quote: doc.into(),
            passage_ref: 1,
        };
        (
            Answer {
                status: Status::Ok,
                confidence: 0.9,
                text: text.into(),
                citations: vec![cite],
                sources_tried: vec!["local".into()],
                timings: Default::default(),
            },
            vec![Scored {
                passage: p,
                score: 1.,
            }],
        )
    }
    #[test]
    fn removes_only_unsupported_claims() {
        let (a, p) =
            case("Ada opened the lab in 1985. Bill opened another. The rate was 3.5 percent.");
        let result = Grounded.verify(a, &p);
        assert_eq!(result.status, Status::LowConfidence);
        assert_eq!(
            result.text,
            "Ada opened the lab in 1985. The rate was 3.5 percent."
        );
        assert!(result.confidence < 0.5);
    }
    #[test]
    fn rejects_false_claims_and_misleading_substrings() {
        for claim in [
            "Ada opened the lab in 1995.",
            "Beth opened the lab in 1985.",
            "The rate was 3.6 percent.",
            "This change was approved.",
            "approved.",
            "The rate was 3.",
        ] {
            let (a, p) = case(claim);
            let r = Grounded.verify_with(a, &p, |_, _| Some(1.));
            assert_eq!(r.status, Status::NotFound);
            assert!(r.citations.is_empty());
        }
    }
    #[test]
    fn references_must_resolve_and_similarity_cannot_override_evidence() {
        let (mut a, p) = case("Ada opened the lab in 1985.");
        assert_eq!(Grounded.verify(a.clone(), &p).status, Status::Ok);
        assert_eq!(
            Grounded.verify_with(a.clone(), &p, |_, _| Some(0.1)).status,
            Status::NotFound
        );
        a.citations[0].passage_ref = 0;
        assert_eq!(Grounded.verify(a.clone(), &p).status, Status::NotFound);
        a.citations[0].passage_ref = 1;
        a.citations[0].url = "forged".into();
        assert_eq!(Grounded.verify(a, &p).status, Status::NotFound);
    }
}
