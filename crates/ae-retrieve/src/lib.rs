#![forbid(unsafe_code)]
//! BM25 retrieval, priors, and rank fusion.
//!
//! Ports the Java prototype `Bm25`/`Retriever` ranking behavior.

use once_cell::sync::Lazy;
use regex::Regex;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Opaque identifier for a source adapter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceId(pub String);

impl SourceId {
    /// Creates a new source identifier.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// The kind of content a passage contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassageKind {
    /// Normal prose text.
    Prose,
    /// Source code or preformatted block.
    Code,
    /// Table content.
    Table,
    /// List content.
    List,
}

/// A passage to rank.
#[derive(Debug, Clone)]
pub struct Passage {
    /// Stable passage identifier.
    pub id: String,
    /// Title of the source document.
    pub doc_title: String,
    /// URL of the source document.
    pub url: String,
    /// Passage text.
    pub text: String,
    /// Source that produced the passage.
    pub source: SourceId,
    /// Zero-based index within the document.
    pub index: u32,
    /// Kind of passage.
    pub kind: PassageKind,
    /// Nearest section heading, if any.
    pub heading: Option<String>,
    /// Multiplicative prior.
    pub prior: f32,
}

impl Passage {
    /// Text used for scoring: title included.
    pub fn scoring_text(&self) -> String {
        let mut out = String::with_capacity(self.doc_title.len() + 1 + self.text.len());
        out.push_str(&self.doc_title);
        out.push(' ');
        out.push_str(&self.text);
        out
    }
}

/// Question type used by priors/routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionType {
    /// Definition question.
    Definition,
    /// How-to question.
    HowTo,
    /// Comparison question.
    Comparison,
    /// Why question.
    Why,
    /// Fact question.
    Fact,
    /// Error/debug question.
    Error,
    /// Recency-sensitive question.
    Recent,
}

/// Query model used by ranking.
#[derive(Debug, Clone)]
pub struct Query {
    /// Original question.
    pub raw: String,
    /// Keyword tokens.
    pub keywords: Vec<String>,
    /// Search query string.
    pub search_query: String,
    /// Detected question type.
    pub qtype: QuestionType,
}

impl Query {
    /// Builds a minimal query from raw text using local tokenization.
    pub fn from_raw(raw: impl Into<String>) -> Self {
        let raw = raw.into();
        let keywords = keywords(&raw);
        let search_query = if keywords.is_empty() {
            raw.clone()
        } else {
            keywords.join(" ")
        };
        Self {
            raw,
            keywords,
            search_query,
            qtype: QuestionType::Fact,
        }
    }
}

/// A scored passage.
#[derive(Debug, Clone)]
pub struct Scored {
    /// The passage.
    pub passage: Passage,
    /// Score.
    pub score: f32,
}

/// Trait for ranking passages.
pub trait Ranker: Send + Sync {
    /// Ranks passages for a query, returning top-k.
    fn rank(&self, ps: &[Passage], q: &Query, k: usize) -> Vec<Scored>;
}

/// Ranking constants used by priors.
pub mod priors {
    /// Lead-passage boost for definition/fact questions.
    pub const LEAD_PASSAGE_BOOST: f32 = 1.6;
    /// Boost when all title tokens are contained in query tokens.
    pub const TITLE_MATCH_BOOST: f32 = 1.3;
    /// Penalty for very short/fragement passages.
    pub const FRAGMENT_PENALTY: f32 = 0.5;
    /// Fragment length threshold (chars).
    pub const FRAGMENT_MAX_CHARS: usize = 60;
    /// Boost when heading tokens overlap query tokens.
    pub const HEADING_OVERLAP_BOOST: f32 = 1.15;
}

static WORD_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[a-z0-9]+(?:[.#+][a-z0-9]+)*").expect("valid regex"));

static STOPWORDS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        "a", "an", "the", "is", "are", "was", "were", "be", "been", "am", "do", "does", "did",
        "of", "to", "in", "on", "at", "for", "from", "by", "with", "and", "or", "but", "not", "no",
        "it", "its", "this", "that", "these", "those", "what", "which", "who", "whom", "whose",
        "when", "where", "why", "how", "can", "could", "should", "would", "will", "shall", "may",
        "might", "i", "you", "he", "she", "we", "they", "me", "my", "your", "our", "their", "as",
        "so", "if", "than", "then", "there", "about", "into", "over", "between", "vs", "versus",
        "use", "using",
    ]
    .into_iter()
    .collect()
});

/// Lowercased keywords with stop-words removed (not stemmed), Java `Text.keywords` parity.
pub fn keywords(s: &str) -> Vec<String> {
    let lower = s.to_lowercase();
    let mut out = Vec::new();
    for m in WORD_RE.find_iter(&lower) {
        let w = m.as_str();
        if !STOPWORDS.contains(w) {
            out.push(w.to_string());
        }
    }
    out
}

fn stem(w: &str) -> String {
    if w.len() > 4 && w.ends_with("ies") {
        let mut s = w[..w.len() - 3].to_string();
        s.push('y');
        return s;
    }
    if w.len() > 5 && w.ends_with("ing") {
        return w[..w.len() - 3].to_string();
    }
    if w.len() > 4 && w.ends_with("ed") {
        return w[..w.len() - 2].to_string();
    }
    if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
        return w[..w.len() - 1].to_string();
    }
    w.to_string()
}

/// Keywords, stemmed - Java `Text.tokens` parity.
pub fn tokens(s: &str) -> Vec<String> {
    keywords(s).into_iter().map(|k| stem(&k)).collect()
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
/// - tokens from `tokens` over `passage.scoring_text()` and query search text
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
        let toks = tokens(&p.scoring_text());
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
