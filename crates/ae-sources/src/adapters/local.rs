//! Local directory corpus adapter.

use std::path::PathBuf;
use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, Fetcher, Query, QuestionType, SourceAdapter, SourceError, SourceId,
};
use async_trait::async_trait;
use tracing::warn;
use url::Url;

/// Adapter that reads `*.txt` files from a local directory.
#[derive(Debug, Clone)]
pub struct LocalDirAdapter {
    dir: PathBuf,
}

impl LocalDirAdapter {
    /// Creates a new adapter reading from `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Returns the configured directory.
    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }
}

#[async_trait]
impl SourceAdapter for LocalDirAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("local")
    }

    fn best_for(&self) -> &'static [QuestionType] {
        &[
            QuestionType::Definition,
            QuestionType::Fact,
            QuestionType::HowTo,
            QuestionType::Comparison,
            QuestionType::Why,
            QuestionType::Error,
            QuestionType::Recent,
        ]
    }

    async fn fetch(&self, _q: &Query, _fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError> {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || Self::new(dir).load())
            .await
            .map_err(|e| SourceError::Other(e.to_string()))?
    }
}

impl LocalDirAdapter {
    /// Read the corpus on a blocking thread, ignoring links and non-text files.
    pub fn load(&self) -> Result<Vec<Document>, SourceError> {
        let mut entries: Vec<PathBuf> = Vec::new();
        let read_dir = std::fs::read_dir(&self.dir).map_err(|e| {
            SourceError::Other(format!("read local dir {}: {e}", self.dir.display()))
        })?;
        for entry in read_dir {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    warn!(error = %e, dir = %self.dir.display(), "skipping unreadable dir entry");
                    continue;
                }
            };
            let path = entry.path();
            let is_txt = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("txt"))
                .unwrap_or(false);
            if is_txt && entry.file_type().is_ok_and(|t| t.is_file()) {
                entries.push(path);
            }
        }
        entries.sort();

        let mut docs = Vec::new();
        for path in entries {
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    warn!(error = %e, path = %path.display(), "skipping unreadable file");
                    continue;
                }
            };
            let text = match String::from_utf8(bytes) {
                Ok(s) => s,
                Err(e) => {
                    warn!(error = %e, path = %path.display(), "skipping non-utf8 file");
                    continue;
                }
            };
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("document")
                .to_string();
            let url = match Url::from_file_path(&path) {
                Ok(u) => u,
                Err(_) => {
                    warn!(path = %path.display(), "skipping file with non-url path");
                    continue;
                }
            };
            docs.push(Document {
                title: stem,
                url: url.into(),
                text,
                source: self.id(),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: None,
                    accepted: false,
                    license: None,
                    lang: None,
                    ..Default::default()
                },
            });
        }
        Ok(docs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::NoopFetcher;

    fn query() -> Query {
        Query {
            raw: "test".to_string(),
            keywords: vec!["test".into()],
            search_query: "test".into(),
            qtype: QuestionType::Fact,
            rewrites: vec![],
            entities: vec![],
        }
    }

    #[tokio::test]
    async fn reads_eval_corpus() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus");
        if !dir.exists() {
            return;
        }
        let adapter = LocalDirAdapter::new(dir);
        let docs = adapter.fetch(&query(), &NoopFetcher).await.unwrap();
        assert!(docs.len() >= 5);
        assert!(docs.iter().any(|d| d.title == "junit"));
        let junit = docs.iter().find(|d| d.title == "junit").unwrap();
        assert!(junit.url.as_str().starts_with("file://"));
        assert!(junit.text.contains("JUnit"));
        assert!(junit.meta.license.is_none());
    }
}
