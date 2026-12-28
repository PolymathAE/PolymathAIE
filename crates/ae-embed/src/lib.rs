#![forbid(unsafe_code)]
//! Optional MiniLM retrieval with reciprocal rank fusion.
use ae_types::Scored;

/// Combine lexical and semantic ranks using equal weights and a 60-rank offset.
/// Keep the lexical order on ties and normalize the best score to its old scale.
pub fn fuse(input: &mut [Scored], semantic: &[f32]) {
    if input.is_empty() || input.len() != semantic.len() {
        return;
    }
    let mut indices = (0..input.len()).collect::<Vec<_>>();
    indices.sort_by(|&a, &b| semantic[b].total_cmp(&semantic[a]));
    let max = input[0].score;
    for (pos, idx) in indices.into_iter().enumerate() {
        input[idx].score = 1. / (61. + pos as f32) + 1. / (61. + idx as f32);
    }
    input.sort_by(|a, b| b.score.total_cmp(&a.score));
    let scale = max / input[0].score;
    for s in input {
        s.score *= scale;
    }
}
#[cfg(feature = "candle")]
mod model;
#[cfg(feature = "candle")]
pub use model::{Error, MiniLm};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agreement_moves_second_above_first() {
        let mut rows = (0..3)
            .map(|i| Scored {
                score: 3. - i as f32,
                passage: ae_types::Passage {
                    id: i.to_string(),
                    doc_title: String::new(),
                    url: String::new(),
                    text: String::new(),
                    source: "local".into(),
                    index: i,
                    kind: ae_types::PassageKind::Prose,
                    heading: None,
                    prior: 1.,
                },
            })
            .collect::<Vec<_>>();
        fuse(&mut rows, &[0., 1., 0.5]);
        assert_eq!(rows[0].passage.index, 1);
        assert!((rows[0].score - 3.).abs() < 1e-5);
    }
}
