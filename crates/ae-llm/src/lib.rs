#![forbid(unsafe_code)]
//! Explicit downloads and CPU inference for a closed list of pinned GGUF models.
use ae_types::LlmError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek},
    path::{Path, PathBuf},
};

#[cfg(feature = "candle")]
mod cpu;
#[cfg(feature = "candle")]
pub use cpu::CpuModel;

#[derive(Serialize, Deserialize, Clone)]
struct Artifact {
    url: String,
    bytes: u64,
    sha256: String,
}
/// Immutable model metadata and the two files required for inference.
#[derive(Serialize, Deserialize, Clone)]
pub struct Model {
    /// Short command-line identifier.
    pub id: String,
    /// Upstream model identifier.
    pub name: String,
    /// Upstream license.
    pub license: String,
    weights: Artifact,
    tokenizer: Artifact,
}

fn err(e: impl std::fmt::Display) -> LlmError {
    LlmError::Backend(e.to_string())
}

/// List pinned revisions. No I/O is performed.
pub fn catalog() -> Result<Vec<Model>, LlmError> {
    serde_json::from_str(include_str!("catalog.json")).map_err(err)
}
/// Find a known identifier. Input is never used as an arbitrary file path.
pub fn lookup(id: &str) -> Result<Model, LlmError> {
    catalog()?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| err("unknown model, see ae models list"))
}
fn root() -> Result<PathBuf, LlmError> {
    if let Some(path) = std::env::var_os("AE_MODEL_DIR") {
        return Ok(path.into());
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .ok_or_else(|| err("set AE_MODEL_DIR to your local model directory"))?;
    Ok(data.join("polymath/models"))
}
fn checked(path: &Path, spec: &Artifact) -> Result<File, LlmError> {
    let mut file = File::open(path).map_err(|e| err(format!("{}: {e}", path.display())))?;
    if !file.metadata().map_err(err)?.is_file() || file.metadata().map_err(err)?.len() != spec.bytes
    {
        return Err(err("model file size mismatch"));
    }
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 1024 * 1024];
    loop {
        let n = file.read(&mut chunk).map_err(err)?;
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
    }
    if format!("{:x}", hash.finalize()) != spec.sha256 {
        return Err(err("model SHA-256 mismatch"));
    }
    file.rewind().map_err(err)?;
    Ok(file)
}
impl Model {
    fn files(&self) -> Result<(File, File), LlmError> {
        let dir = root()?.join(&self.id);
        Ok((
            checked(&dir.join("tokenizer.json"), &self.tokenizer)?,
            checked(&dir.join("model.gguf"), &self.weights)?,
        ))
    }
    /// SHA-256 verification without downloading missing files.
    pub async fn verify(&self) -> Result<(), LlmError> {
        let model = lookup(&self.id)?;
        tokio::task::spawn_blocking(move || model.files().map(|_| ()))
            .await
            .map_err(err)?
    }
    /// Stage unverified data beside the destination. An existing file is
    /// replaced only after a complete transfer and matching SHA-256.
    pub async fn download(&self) -> Result<(), LlmError> {
        let model = lookup(&self.id)?;
        let dir = root()?.join(&model.id);
        tokio::fs::create_dir_all(&dir).await.map_err(err)?;
        for (filename, spec) in [
            ("tokenizer.json", model.tokenizer),
            ("model.gguf", model.weights),
        ] {
            let path = dir.join(filename);
            let (dest, manifest) = (path.clone(), spec.clone());
            if tokio::task::spawn_blocking(move || checked(&dest, &manifest).is_ok())
                .await
                .map_err(err)?
            {
                continue;
            }
            let tmp = tempfile::NamedTempFile::new_in(&dir).map_err(err)?;
            let mut output = tokio::fs::File::from_std(tmp.reopen().map_err(err)?);
            ae_fetch::model_file(&spec.url, spec.bytes, &mut output)
                .await
                .map_err(|e| LlmError::Network(e.to_string()))?;
            output.sync_all().await.map_err(err)?;
            drop(output);
            tokio::task::spawn_blocking(move || {
                checked(tmp.path(), &spec)?;
                tmp.persist(&path).map_err(err)?;
                Ok::<(), LlmError>(())
            })
            .await
            .map_err(err)??;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_is_pinned_and_rejects_paths() {
        assert!(lookup("../../etc").is_err());
        let models = catalog().unwrap();
        assert!(models.len() >= 3);
        for model in models {
            assert_eq!(model.license, "Apache-2.0");
            for f in [model.weights, model.tokenizer] {
                assert_eq!(f.sha256.len(), 64);
                assert!(f.url.starts_with("https://huggingface.co/"));
                assert_eq!(
                    f.url
                        .split("/resolve/")
                        .nth(1)
                        .unwrap()
                        .split('/')
                        .next()
                        .unwrap()
                        .len(),
                    40
                );
            }
        }
    }
    #[test]
    fn corrupt_artifacts_never_load() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let spec = Artifact {
            url: String::new(),
            sha256: format!("{:x}", Sha256::digest(b"abc")),
            bytes: 3,
        };
        for (bytes, ok) in [("ab", false), ("abd", false), ("abc", true)] {
            std::fs::write(file.path(), bytes).unwrap();
            assert_eq!(checked(file.path(), &spec).is_ok(), ok);
        }
    }
}
