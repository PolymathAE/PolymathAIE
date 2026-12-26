use ae_types::{Query, Reranker, Scored};
use candle_core::{DType, Device, Tensor};
use candle_transformers::models::bert::BertModel;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokenizers::Tokenizer;

/// Model validation or execution failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// File read failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Unknown model file or checksum mismatch.
    #[error("MiniLM digest mismatch: {0}")]
    Integrity(String),
    /// Inference failure.
    #[error(transparent)]
    Tensor(#[from] candle_core::Error),
    /// Model configuration.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// Invalid tokenizer or missing tokens.
    #[error("tokenizer: {0}")]
    Tokens(String),
    /// Background executor.
    #[error(transparent)]
    Worker(#[from] tokio::task::JoinError),
}
fn checked(dir: &Path, file: &str, size: u64, digest: &str) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    std::fs::File::open(dir.join(file))?
        .take(size + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size || format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(Error::Integrity(file.to_string()));
    }
    Ok(bytes)
}
struct Model {
    net: BertModel,
    tokenizer: Tokenizer,
    passages: Mutex<HashMap<[u8; 32], Vec<f32>>>,
}
impl Model {
    fn load(dir: &Path) -> Result<Self, Error> {
        let config = serde_json::from_slice(&checked(
            dir,
            "config.json",
            612,
            "953f9c0d463486b10a6871cc2fd59f223b2c70184f49815e7efbcab5d8908b41",
        )?)?;
        let mut tokenizer = Tokenizer::from_bytes(checked(
            dir,
            "tokenizer.json",
            466247,
            "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037",
        )?)
        .map_err(|e| Error::Tokens(e.to_string()))?;
        tokenizer.with_padding(Some(tokenizers::PaddingParams::default()));
        tokenizer
            .with_truncation(Some(tokenizers::TruncationParams {
                max_length: 256,
                ..Default::default()
            }))
            .map_err(|e| Error::Tokens(e.to_string()))?;
        let weights = checked(
            dir,
            "model.safetensors",
            90868376,
            "53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db",
        )?;
        let vars =
            candle_nn::VarBuilder::from_buffered_safetensors(weights, DType::F32, &Device::Cpu)?;
        let net = BertModel::load(vars, &config)?;
        Ok(Self {
            net,
            tokenizer,
            passages: Mutex::default(),
        })
    }
    fn encode(&self, texts: Vec<&str>) -> Result<Vec<Vec<f32>>, Error> {
        let enc = self
            .tokenizer
            .encode_batch(texts, true)
            .map_err(|e| Error::Tokens(e.to_string()))?;
        let len = enc
            .first()
            .ok_or_else(|| Error::Tokens("empty batch".into()))?
            .len();
        let shape = (enc.len(), len);
        let ids = Tensor::from_vec(
            enc.iter()
                .flat_map(|e| e.get_ids().iter().copied())
                .collect(),
            shape,
            &Device::Cpu,
        )?;
        let mask = Tensor::from_vec(
            enc.iter()
                .flat_map(|e| e.get_attention_mask().iter().copied())
                .collect(),
            shape,
            &Device::Cpu,
        )?;
        let hidden = self.net.forward(&ids, &ids.zeros_like()?, Some(&mask))?;
        // Normalizing after a masked sum is identical to normalizing after a masked mean.
        let sums = hidden
            .broadcast_mul(&mask.to_dtype(DType::F32)?.unsqueeze(2)?)?
            .sum(1)?;
        let norm = sums
            .sqr()?
            .sum_keepdim(1)?
            .sqrt()?
            .clamp(1e-12f32, f32::MAX)?;
        Ok(sums.broadcast_div(&norm)?.to_vec2::<f32>()?)
    }
    fn score(&self, question: &str, passages: &[Scored]) -> Result<Vec<f32>, Error> {
        let query = self
            .encode(vec![question])?
            .pop()
            .ok_or_else(|| Error::Tokens("missing query".into()))?;
        let mut scores = vec![0.; passages.len()];
        let mut missing = Vec::new();
        let dot = |v: &Vec<f32>| v.iter().zip(&query).map(|(a, b)| a * b).sum::<f32>();
        {
            let cache = self.passages.lock().unwrap_or_else(|e| e.into_inner());
            for (idx, p) in passages.iter().enumerate() {
                let key: [u8; 32] = Sha256::digest(p.passage.text.as_bytes()).into();
                if let Some(v) = cache.get(&key) {
                    scores[idx] = dot(v);
                } else {
                    missing.push((idx, key, p.passage.text.as_str()));
                }
            }
        }
        missing.sort_by_key(|r| r.2.len());
        for chunk in missing.chunks(8) {
            let vectors = self.encode(chunk.iter().map(|r| r.2).collect())?;
            let mut cache = self.passages.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() + chunk.len() > 2048 {
                cache.clear();
            }
            for ((idx, key, _), v) in chunk.iter().zip(vectors) {
                scores[*idx] = dot(&v);
                cache.insert(*key, v);
            }
        }
        Ok(scores)
    }
}
/// Pinned all-MiniLM-L6-v2 on CPU. No network access or persistent query history.
#[derive(Clone)]
pub struct MiniLm(Arc<Model>);
impl MiniLm {
    /// Verify and load a local model bundle.
    pub async fn load(dir: PathBuf) -> Result<Self, Error> {
        tokio::task::spawn_blocking(move || Model::load(&dir).map(|m| Self(Arc::new(m)))).await?
    }
    /// Compute cosine support for a claim on a blocking inference worker.
    pub fn similarity(&self, claim: &str, evidence: &Scored) -> Result<f32, Error> {
        self.0
            .score(claim, std::slice::from_ref(evidence))?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Tokens("missing similarity".into()))
    }
    /// Strict variant for evaluation. Never silently report lexical results as semantic.
    pub async fn try_rerank(
        &self,
        mut input: Vec<Scored>,
        q: &Query,
        k: usize,
    ) -> Result<Vec<Scored>, Error> {
        if input.len() > 1 {
            input.truncate(50);
            let model = self.0.clone();
            let question = q.raw.clone();
            return tokio::task::spawn_blocking(move || {
                let scores = model.score(&question, &input)?;
                super::fuse(&mut input, &scores);
                input.truncate(k);
                Ok(input)
            })
            .await?;
        }
        input.truncate(k);
        Ok(input)
    }
}
#[async_trait::async_trait]
impl Reranker for MiniLm {
    async fn rerank(&self, mut input: Vec<Scored>, q: &Query, k: usize) -> Vec<Scored> {
        match self.try_rerank(input.clone(), q, k).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error=%e,"falling back to lexical ranking");
                input.truncate(k);
                input
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn altered_file_is_rejected_before_inference() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(matches!(
            super::checked(root, "Cargo.toml", 1, ""),
            Err(super::Error::Integrity(_))
        ));
    }
}
