#![forbid(unsafe_code)]
//! Optional reranker using hashed bag-of-words vectors and reciprocal rank fusion.
//!
//! This stays dependency-light so the default binary does not download models.
//! A candle MiniLM backend can replace [`HashReranker`] later behind the same trait.

use ae_text::tokens;
use ae_types::{Query, Reranker, Scored};
use async_trait::async_trait;
use std::collections::HashMap;

const DIM: usize = 256;
const RRF_K: f32 = 60.0;

/// Hashed embedding reranker with reciprocal rank fusion.
#[derive(Debug, Default, Clone, Copy)]
pub struct HashReranker;

impl HashReranker {
    /// Creates a new reranker.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

fn hash_token(token: &str) -> usize {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in token.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    (h as usize) % DIM
}

fn embed(text: &str) -> [f32; DIM] {
    let mut v = [0.0f32; DIM];
    let mut counts: HashMap<usize, f32> = HashMap::new();
    for token in tokens(text) {
        *counts.entry(hash_token(&token)).or_insert(0.0) += 1.0;
    }
    for (i, c) in counts {
        v[i] = c;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

fn cosine(a: &[f32; DIM], b: &[f32; DIM]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Fuses two ranked lists with reciprocal rank fusion.
#[must_use]
pub fn fuse(bm25: &[Scored], dense: &[Scored], k: usize) -> Vec<Scored> {
    let mut scores: HashMap<String, (Scored, f32)> = HashMap::new();
    for (rank, item) in bm25.iter().enumerate() {
        let add = 1.0 / (RRF_K + rank as f32 + 1.0);
        scores
            .entry(item.passage.id.clone())
            .and_modify(|(_, s)| *s += add)
            .or_insert((item.clone(), add));
    }
    for (rank, item) in dense.iter().enumerate() {
        let add = 1.0 / (RRF_K + rank as f32 + 1.0);
        scores
            .entry(item.passage.id.clone())
            .and_modify(|(_, s)| *s += add)
            .or_insert((item.clone(), add));
    }
    let mut out: Vec<Scored> = scores
        .into_values()
        .map(|(mut item, score)| {
            item.score = score;
            item
        })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.truncate(k);
    out
}

#[async_trait]
impl Reranker for HashReranker {
    async fn rerank(&self, input: Vec<Scored>, q: &Query, k: usize) -> Vec<Scored> {
        if input.is_empty() || k == 0 {
            return Vec::new();
        }
        let qv = embed(&q.raw);
        let mut dense = input.clone();
        for item in &mut dense {
            item.score = cosine(&qv, &embed(&item.passage.text));
        }
        dense.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        fuse(&input, &dense, k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_types::{Passage, PassageKind, QuestionType};

    fn scored(id: &str, text: &str, score: f32) -> Scored {
        Scored {
            score,
            passage: Passage {
                id: id.into(),
                doc_title: id.into(),
                url: String::new(),
                text: text.into(),
                source: "local".into(),
                index: 0,
                kind: PassageKind::Prose,
                heading: None,
                prior: 1.0,
            },
        }
    }

    #[tokio::test]
    async fn prefers_semantically_closer_passage() {
        let q = Query {
            raw: "What is mutation testing?".into(),
            keywords: vec!["mutation".into(), "testing".into()],
            search_query: "mutation testing".into(),
            qtype: QuestionType::Definition,
            rewrites: vec![],
            entities: vec![],
        };
        let input = vec![
            scored("a", "Maven uses an XML file named pom.xml.", 2.0),
            scored(
                "b",
                "Mutation testing measures the percentage of mutants killed.",
                1.0,
            ),
        ];
        let out = HashReranker.rerank(input, &q, 2).await;
        assert_eq!(out[0].passage.id, "b");
    }
}
