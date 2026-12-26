#![forbid(unsafe_code)]
//! A local snapshot or an explicitly selected remote source set.
use ae_fetch::{FetchClient, FetchConfig};
use ae_passages::TextSplitter;
use ae_query::RuleRouter;
use ae_reader::ExtractiveReader;
use ae_retrieve::HybridRanker;
use ae_sources::adapters::{local::LocalDirAdapter, wikipedia::WikipediaAdapter};
use ae_sources::{all_adapters, SourcesConfig};
use ae_types::{
    duration_ms, not_found_answer, Answer, Document, Fetcher, NoopSink, Passage, Query, Ranker,
    Reader, Router, Scored, SourceAdapter, Splitter, Timings, Verifier,
};
use ae_verify::LexicalVerifier;
use std::{path::PathBuf, sync::Arc, time::Instant};

/// Failure to load evidence or run a pipeline stage.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Requested document was not part of the local snapshot.
    #[error("unknown document")]
    UnknownDocument,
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

enum Mode {
    Local {
        passages: Arc<Vec<Passage>>,
        titles: Vec<String>,
        ranges: Vec<std::ops::Range<usize>>,
    },
    Remote {
        sources: Vec<String>,
        local_dir: Option<PathBuf>,
    },
}

/// Reusable answer engine. Local mode never constructs an HTTP client.
#[derive(Clone)]
pub struct Engine {
    mode: Arc<Mode>,
    client: Arc<tokio::sync::OnceCell<FetchClient>>,
}

fn split(docs: &[Document]) -> Vec<Passage> {
    docs.iter()
        .flat_map(|doc| TextSplitter.split(doc))
        .collect()
}

fn fetch_config() -> FetchConfig {
    FetchConfig {
        cache_dir: std::env::var_os("XDG_CACHE_HOME").map(|p| PathBuf::from(p).join("polymath")),
        ..Default::default()
    }
}

impl Engine {
    /// Take a snapshot of the UTF-8 text files in a directory.
    pub async fn local(dir: PathBuf) -> Result<Self, Error> {
        tokio::task::spawn_blocking(move || {
            let docs = LocalDirAdapter::new(dir.canonicalize()?).load()?;
            let titles = docs.iter().map(|d| d.title.clone()).collect();
            let mut passages = Vec::new();
            let mut ranges = Vec::new();
            for doc in &docs {
                let start = passages.len();
                passages.extend(TextSplitter.split(doc));
                ranges.push(start..passages.len());
            }
            Ok(Self {
                mode: Arc::new(Mode::Local {
                    passages: Arc::new(passages),
                    titles,
                    ranges,
                }),
                client: Arc::default(),
            })
        })
        .await?
    }

    /// Search Wikipedia using the guarded HTTP fetcher.
    pub fn wikipedia() -> Self {
        Self::remote(vec!["wikipedia".into()], None)
    }

    /// Search the selected remote adapters, optionally including a local directory.
    pub fn remote(sources: Vec<String>, local_dir: Option<PathBuf>) -> Self {
        Self {
            mode: Arc::new(Mode::Remote { sources, local_dir }),
            client: Arc::default(),
        }
    }

    /// Loaded document titles, empty in remote mode.
    pub fn titles(&self) -> &[String] {
        match self.mode.as_ref() {
            Mode::Local { titles, .. } => titles,
            Mode::Remote { .. } => &[],
        }
    }

    /// Name of the configured source.
    pub fn source(&self) -> &'static str {
        match self.mode.as_ref() {
            Mode::Local { .. } => "local",
            Mode::Remote { sources, .. } if sources.as_slice() == ["wikipedia"] => "wikipedia",
            Mode::Remote { .. } => "remote",
        }
    }

    /// Analyze, retrieve and read a question.
    pub async fn ask(&self, question: &str) -> Result<ResultSet, Error> {
        self.ask_in(question, None).await
    }

    async fn client(&self) -> Result<FetchClient, Error> {
        let client = self
            .client
            .get_or_try_init(|| async {
                tokio::task::spawn_blocking(|| FetchClient::new(fetch_config()))
                    .await?
                    .map_err(Error::from)
            })
            .await?;
        Ok(client.for_question())
    }

    async fn remote_passages(&self, q: &Query) -> Result<Arc<Vec<Passage>>, Error> {
        let Mode::Remote { sources, local_dir } = self.mode.as_ref() else {
            return Ok(Arc::new(Vec::new()));
        };
        let client = Arc::new(self.client().await?);
        let adapters = all_adapters(&SourcesConfig {
            local_dir: local_dir.clone(),
            wikipedia_hits: 5,
            enabled: sources.clone(),
        });
        let selected = if sources.len() == 1 {
            sources.clone()
        } else {
            RuleRouter
                .select(q)
                .into_iter()
                .filter(|id| sources.iter().any(|s| s == id))
                .collect::<Vec<_>>()
        };
        let selected = if selected.is_empty() {
            sources.clone()
        } else {
            selected
        };

        let mut docs = Vec::new();
        if selected.iter().any(|s| s == "wikipedia") {
            let mut search = q.clone();
            search.search_query = ae_query::encyclopedia_search(q);
            match WikipediaAdapter::default()
                .fetch(&search, client.as_ref())
                .await
            {
                Ok(mut found) => docs.append(&mut found),
                Err(e) => tracing::warn!(error = %e, "wikipedia adapter failed"),
            }
        }
        for adapter in adapters {
            if adapter.id() == "wikipedia" {
                continue;
            }
            if !selected.iter().any(|s| s == &adapter.id()) {
                continue;
            }
            match adapter.fetch(q, client.as_ref() as &dyn Fetcher).await {
                Ok(mut found) => docs.append(&mut found),
                Err(e) => tracing::warn!(source = %adapter.id(), error = %e, "adapter failed"),
            }
        }
        tokio::task::spawn_blocking(move || Arc::new(split(&docs)))
            .await
            .map_err(Error::from)
    }

    /// Limit retrieval to an optional index into the loaded titles.
    pub async fn ask_in(
        &self,
        question: &str,
        document: Option<usize>,
    ) -> Result<ResultSet, Error> {
        let start = Instant::now();
        let q = ae_query::analyze(question.trim());
        let mut timings = Timings::default();
        let (passages, range) = match self.mode.as_ref() {
            Mode::Local {
                passages, ranges, ..
            } => {
                let range = document
                    .map(|id| ranges.get(id).cloned().ok_or(Error::UnknownDocument))
                    .transpose()?;
                (passages.clone(), range)
            }
            Mode::Remote { .. } => {
                if document.is_some() {
                    return Err(Error::UnknownDocument);
                }
                (self.remote_passages(&q).await?, None)
            }
        };
        timings
            .stages_ms
            .insert("prepare".into(), duration_ms(start.elapsed()));
        let rank = Instant::now();
        let (q, evidence) = tokio::task::spawn_blocking(move || {
            let slice = match &range {
                Some(r) => &passages[r.clone()],
                None => passages.as_slice(),
            };
            let ranked = HybridRanker.rank(slice, &q, 5);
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
        answer = LexicalVerifier.verify(answer, &evidence);
        timings
            .stages_ms
            .insert("read".into(), duration_ms(read.elapsed()));
        timings.total_ms = duration_ms(start.elapsed());
        answer.timings = timings;
        answer.sources_tried = vec![self.source().into()];
        Ok(ResultSet { answer, evidence })
    }
}
