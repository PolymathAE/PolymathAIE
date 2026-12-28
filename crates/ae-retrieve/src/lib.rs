#![forbid(unsafe_code)]
//! BM25 retrieval, priors, and rank fusion.
//!
//! Ports the Java prototype `Bm25`/`Retriever` ranking behavior.

pub use ae_text::{keywords, tokens};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub use ae_types::{Passage, PassageKind, Query, QuestionType, Ranker, Scored, SourceId};

/// Ranking constants used by priors.
pub mod priors {
    /// Lead-passage boost for definition/fact questions.
    pub const LEAD_PASSAGE_BOOST: f32 = 1.6;
    /// Boost when all title tokens are contained in query tokens.
    pub const TITLE_MATCH_BOOST: f32 = 1.3;
    /// Prefer encyclopedic introductions over incidental mentions in long articles.
    pub const ARTICLE_LEAD_BOOST: f32 = 2.0;
    /// An introduction to the named subject is stronger than a related article.
    pub const SUBJECT_LEAD_BOOST: f32 = 2.0;
    /// For attribution questions, favor a passive construction naming the agent.
    pub const ATTRIBUTION_BOOST: f32 = 8.0;
    /// Back matter contains keywords but rarely supports a direct answer.
    pub const BACK_MATTER_PENALTY: f32 = 0.1;
    /// Penalty for very short fragment passages.
    pub const FRAGMENT_PENALTY: f32 = 0.5;
    /// Fragment length threshold (chars).
    pub const FRAGMENT_MAX_CHARS: usize = 60;
    /// Boost when heading tokens overlap query tokens.
    pub const HEADING_OVERLAP_BOOST: f32 = 1.15;
}

fn query_tokens(q: &Query) -> Vec<String> {
    let from_search = tokens(&q.search_query);
    if !from_search.is_empty() {
        return from_search;
    }
    tokens(&q.raw)
}

/// BM25 ranker with Java-prototype parity.
///
/// - k1 = 1.5, b = 0.75
/// - tokens from `tokens` over `the title and passage text` and query search text
/// - IDF = ln(1 + (n - d + 0.5)/(d + 0.5))
/// - keeps positive scores sorted descending and truncates to k
#[derive(Debug, Default, Clone, Copy)]
pub struct Bm25;

impl Bm25 {
    /// BM25 k1 parameter.
    pub const K1: f32 = 1.5;
    /// BM25 b parameter.
    pub const B: f32 = 0.75;

    /// Creates a new BM25 ranker.
    pub fn new() -> Self {
        Self
    }
}

impl Ranker for Bm25 {
    fn rank(&self, ps: &[Passage], q: &Query, k: usize) -> Vec<Scored> {
        rank_bm25(ps, q, k)
    }
}

fn rank_bm25(passages: &[Passage], q: &Query, k: usize) -> Vec<Scored> {
    let n = passages.len();
    if n == 0 || k == 0 {
        return Vec::new();
    }

    let mut tfs: Vec<HashMap<String, usize>> = Vec::with_capacity(n);
    let mut lens: Vec<usize> = Vec::with_capacity(n);
    let mut df: HashMap<String, usize> = HashMap::new();
    let mut total_len: usize = 0;

    for p in passages {
        let toks = tokens(&format!("{} {}", p.doc_title, p.text));
        let mut tf: HashMap<String, usize> = HashMap::new();
        for t in &toks {
            *tf.entry(t.clone()).or_insert(0) += 1;
        }
        for t in tf.keys() {
            *df.entry(t.clone()).or_insert(0) += 1;
        }
        total_len += toks.len();
        lens.push(toks.len());
        tfs.push(tf);
    }

    let avg_len = (total_len as f32 / n as f32).max(1.0);
    let mut seen = HashSet::new();
    let mut unique_query: Vec<String> = Vec::new();
    for t in query_tokens(q) {
        if seen.insert(t.clone()) {
            unique_query.push(t);
        }
    }

    let mut scored: Vec<Scored> = Vec::new();
    for i in 0..n {
        let mut score: f32 = 0.0;
        let len_i = lens[i] as f32;
        for t in &unique_query {
            let f = *tfs[i].get(t).unwrap_or(&0) as f32;
            if f == 0.0 {
                continue;
            }
            let d = *df.get(t).unwrap_or(&0) as f32;
            let n_f = n as f32;
            let idf = ((1.0 + (n_f - d + 0.5) / (d + 0.5)) as f64).ln() as f32;
            let denom = f + Bm25::K1 * (1.0 - Bm25::B + Bm25::B * len_i / avg_len);
            score += idf * (f * (Bm25::K1 + 1.0)) / denom;
        }
        if score > 0.0 {
            scored.push(Scored {
                passage: passages[i].clone(),
                score,
            });
        }
    }

    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    if scored.len() > k {
        scored.truncate(k);
    }
    scored
}

/// Applies multiplicative priors to BM25-scored passages (Java `Retriever.rerank` parity plus extras).
///
/// Java-parity rules:
/// - lead passage index==0 ×1.6 for Definition/Fact
/// - title tokens all contained in query tokens ×1.3
/// - text len < 60 ×0.5
///
/// Additional priors:
/// - heading-match boost (×1.15 when heading tokens overlap query tokens)
/// - passage.prior is multiplicative (Stack Exchange accepted-answer / vote prior etc.)
pub fn apply_priors(mut scored: Vec<Scored>, q: &Query, k: usize) -> Vec<Scored> {
    let q_tokens: HashSet<String> = query_tokens(q).into_iter().collect();
    let lead_matters = matches!(q.qtype, QuestionType::Definition | QuestionType::Fact);

    let lower = q.raw.to_lowercase();
    let attribution = lower
        .strip_prefix("who ")
        .and_then(|rest| rest.split_whitespace().next())
        .filter(|verb| verb.ends_with("ed"))
        .map(|verb| format!("{verb} by "));

    // Different accounts of the same work may use different creation verbs.
    let creation = matches!(
        lower.split_whitespace().nth(1),
        Some("created" | "developed" | "designed" | "invented" | "built")
    );
    for s in &mut scored {
        let mut score = s.score;
        let p = &s.passage;

        if lead_matters && p.index == 0 {
            score *= priors::LEAD_PASSAGE_BOOST;
        }

        let title_toks = tokens(&p.doc_title);
        if !title_toks.is_empty() && title_toks.iter().all(|t| q_tokens.contains(t)) {
            score *= priors::TITLE_MATCH_BOOST;
        }

        if p.source == "wikipedia" {
            if let Some(phrase) = &attribution {
                let text = p.text.to_lowercase();
                let related = creation
                    && [
                        "designed by ",
                        "invented by ",
                        "created by ",
                        "developed by ",
                        "built by ",
                    ]
                    .iter()
                    .any(|predicate| text.contains(predicate));
                if (text.contains(phrase) || related)
                    && !title_toks.is_empty()
                    && title_toks.iter().all(|t| q_tokens.contains(t))
                {
                    score *= priors::ATTRIBUTION_BOOST;
                }
            }
            if lead_matters && p.index == 0 {
                score *= priors::ARTICLE_LEAD_BOOST;
                // Exact words distinguish proper names that share the same stems.
                let title_words = keywords(&p.doc_title);
                if !title_words.is_empty()
                    && title_words.iter().all(|word| q.keywords.contains(word))
                {
                    score *= priors::SUBJECT_LEAD_BOOST;
                }
            }
            if matches!(
                p.heading.as_deref(),
                Some(
                    "See also"
                        | "External links"
                        | "References"
                        | "Further reading"
                        | "Bibliography"
                )
            ) {
                score *= priors::BACK_MATTER_PENALTY;
            }
        }

        if p.text.chars().count() < priors::FRAGMENT_MAX_CHARS {
            score *= priors::FRAGMENT_PENALTY;
        }

        if let Some(heading) = &p.heading {
            let heading_toks = tokens(heading);
            if !heading_toks.is_empty() && heading_toks.iter().any(|t| q_tokens.contains(t)) {
                score *= priors::HEADING_OVERLAP_BOOST;
            }
        }

        // Multiplicative prior from passage metadata (e.g. accepted answer / votes).
        if p.prior.is_finite() && p.prior > 0.0 {
            score *= p.prior;
        }

        s.score = score;
    }

    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    if scored.len() > k {
        scored.truncate(k);
    }
    scored
}

/// Hybrid ranker: BM25 + priors.
#[derive(Debug, Default, Clone, Copy)]
pub struct HybridRanker;

impl HybridRanker {
    /// Creates a new hybrid ranker.
    pub fn new() -> Self {
        Self
    }
}

impl Ranker for HybridRanker {
    fn rank(&self, ps: &[Passage], q: &Query, k: usize) -> Vec<Scored> {
        let bm25 = rank_bm25(ps, q, usize::MAX);
        apply_priors(bm25, q, k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(title: &str, text: &str, index: u32) -> Scored {
        Scored {
            score: 1.0,
            passage: Passage {
                id: format!("{title}-{index}"),
                doc_title: title.into(),
                url: String::new(),
                text: text.into(),
                source: "wikipedia".into(),
                index,
                kind: PassageKind::Prose,
                heading: None,
                prior: 1.0,
            },
        }
    }

    #[test]
    fn prefers_named_subject_and_direct_attribution() {
        let q = Query {
            raw: "Who founded River Labs?".into(),
            keywords: keywords("Who founded River Labs?"),
            search_query: "founded river labs".into(),
            qtype: QuestionType::Fact,
            entities: vec![],
            rewrites: vec![],
        };
        let lead = "Research organization with laboratories and offices throughout the country.";
        let scored = apply_priors(
            vec![
                article("Rivers Lab", lead, 0),
                article("River Labs", lead, 0),
                article(
                    "River Labs",
                    "The institute was founded by an international group of local researchers.",
                    1,
                ),
            ],
            &q,
            3,
        );
        assert_eq!(scored[0].passage.index, 1);
        assert_eq!(scored[1].passage.doc_title, "River Labs");
    }
}
