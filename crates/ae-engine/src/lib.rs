#![forbid(unsafe_code)]
//! A local snapshot or an explicitly selected Wikipedia source.
use ae_fetch::{FetchClient, FetchConfig};
use ae_passages::TextSplitter;
use ae_reader::ExtractiveReader;
use ae_retrieve::HybridRanker;
use ae_sources::adapters::{local::LocalDirAdapter, wikipedia::WikipediaAdapter};
use ae_types::{
    duration_ms, not_found_answer, Answer, Document, NoopSink, Passage, Ranker, Reader, Scored,
    SourceAdapter, Splitter, Timings,
};
use std::{path::PathBuf, sync::Arc, time::Instant};

/// Failure to load evidence or run a pipeline stage.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid directory.
    #[error("corpus: {0}")]
    Io(#[from] std::io::Error),
    /// Adapter failure.
    #[error(transparent)]
    Source(#[from] ae_types::SourceError),
    /// HTTP client initialization failed.
    #[error(transparent)]
    Fetch(#[from] ae_fetch::FetchError),
    /// Worker failed.
    #[error(transparent)]
    Worker(#[from] tokio::task::JoinError),
    /// Reader failed.
    #[error(transparent)]
    Reader(#[from] ae_types::ReadError),
}

/// Answer and ranked passages for inspection and evaluation.
pub struct ResultSet {
    /// Final cited answer, or NOT_FOUND.
    pub answer: Answer,
    /// Top five passages in descending relevance.
    pub evidence: Vec<Scored>,
}

/// Reusable answer engine. Local mode never constructs an HTTP client.
#[derive(Clone)]
pub struct Engine {
    local: Option<Arc<Vec<Passage>>>,
    titles: Vec<String>,
}

fn split(docs: &[Document]) -> Vec<Passage> {
    docs.iter()
        .flat_map(|doc| TextSplitter.split(doc))
        .collect()
}

impl Engine {
    /// Take a snapshot of the UTF-8 text files in a directory.
    pub async fn local(dir: PathBuf) -> Result<Self, Error> {
        tokio::task::spawn_blocking(move || {
            let docs = LocalDirAdapter::new(dir.canonicalize()?).load()?;
            let titles = docs.iter().map(|d| d.title.clone()).collect();
            Ok(Self {
                local: Some(Arc::new(split(&docs))),
                titles,
            })
        })
        .await?
    }

    /// Search Wikipedia using the guarded HTTP fetcher.
    pub fn wikipedia() -> Self {
        Self {
            local: None,
            titles: vec![],
        }
    }

    /// Loaded document titles, empty in remote mode.
    pub fn titles(&self) -> &[String] {
        &self.titles
    }

    /// Name of the configured source.
    pub fn source(&self) -> &'static str {
        if self.local.is_some() {
            "local"
        } else {
            "wikipedia"
        }
    }

    /// Analyze, retrieve and read a question.
    pub async fn ask(&self, question: &str) -> Result<ResultSet, Error> {
        let start = Instant::now();
        let q = ae_query::analyze(question.trim());
        let mut timings = Timings::default();
        let passages = if let Some(snapshot) = &self.local {
            snapshot.clone()
        } else {
            let client = tokio::task::spawn_blocking(|| FetchClient::new(FetchConfig {
                cache_dir: None,
                ..Default::default()
            })).await??;
            let docs = WikipediaAdapter::default().fetch(&q, &client).await?;
            tokio::task::spawn_blocking(move || Arc::new(split(&docs))).await?
        };
        timings
            .stages_ms
            .insert("prepare".into(), duration_ms(start.elapsed()));
        let rank = Instant::now();
        let (q, evidence) = tokio::task::spawn_blocking(move || {
            let ranked = HybridRanker.rank(&passages, &q, 5);
            (q, ranked)
        })
        .await?;
        timings
            .stages_ms
            .insert("rank".into(), duration_ms(rank.elapsed()));
        let read = Instant::now();
        let mut answer = if evidence.is_empty() {
            not_found_answer(vec![], Timings::default())
        } else {
            ExtractiveReader.read(&q, &evidence, &mut NoopSink).await?
        };
        timings
            .stages_ms
            .insert("read".into(), duration_ms(read.elapsed()));
        timings.total_ms = duration_ms(start.elapsed());
        answer.timings = timings;
        answer.sources_tried = vec![self.source().into()];
        Ok(ResultSet { answer, evidence })
    }
}
