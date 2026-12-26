#![forbid(unsafe_code)]
//! Local snapshots and explicitly enabled remote sources.
pub mod feedback;
use ae_fetch::{FetchClient, FetchConfig};
use ae_passages::TextSplitter;
use ae_reader::ExtractiveReader;
use ae_retrieve::HybridRanker;
use ae_sources::adapters::local::LocalDirAdapter;
use ae_types::{
    duration_ms, not_found_answer, Answer, Document, NoopSink, Passage, Ranker, Reader, Scored,
    Splitter, Timings,
};
use std::{path::PathBuf, sync::Arc, time::Instant};

/// Failure to load evidence or run a pipeline stage.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Optional embedding model failed validation or inference.
    #[cfg(feature = "embed")]
    #[error(transparent)]
    Embed(#[from] ae_embed::Error),
    /// Requested document was not part of the local snapshot.
    #[error("unknown document")]
    UnknownDocument,
    /// No online provider returned before the shared deadline.
    #[error("no online source responded within the deadline")]
    Unavailable,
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
    reader: Arc<dyn Reader>,
    generated: bool,
    weights: std::collections::BTreeMap<String, f32>,
    #[cfg(feature = "embed")]
    semantic: Option<ae_embed::MiniLm>,
    mode: &'static str,
    local: Option<Arc<Vec<Passage>>>,
    client: Arc<tokio::sync::OnceCell<FetchClient>>,
    titles: Vec<String>,
    ranges: Vec<std::ops::Range<usize>>,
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
            let mut passages = Vec::new();
            let mut ranges = Vec::new();
            for doc in &docs {
                let start = passages.len();
                passages.extend(TextSplitter.split(doc));
                ranges.push(start..passages.len());
            }
            Ok(Self {
                #[cfg(feature = "embed")]
                semantic: None,
                reader: Arc::new(ExtractiveReader),
                generated: false,
                weights: Default::default(),
                mode: "local",
                local: Some(Arc::new(passages)),
                client: Arc::default(),
                ranges,
                titles,
            })
        })
        .await?
    }

    /// Search Wikipedia using the guarded HTTP fetcher.
    pub fn wikipedia() -> Self {
        Self {
            #[cfg(feature = "embed")]
            semantic: None,
            reader: Arc::new(ExtractiveReader),
            generated: false,
            weights: Default::default(),
            mode: "wikipedia",
            local: None,
            client: Arc::default(),
            titles: vec![],
            ranges: vec![],
        }
    }

    /// Opt into a previously downloaded GGUF model. No implicit network use.
    #[cfg(feature = "llm")]
    pub async fn with_model(mut self, id: &str) -> Result<Self, ae_types::LlmError> {
        let model = ae_llm::CpuModel::load(id).await?;
        self.generated = true;
        self.reader = Arc::new(ae_reader::LlmReader::selector(Arc::new(
            model.citation_mode(),
        )));
        Ok(self)
    }

    /// Run the full quotation prompt. Only verified sentences can leave the engine.
    #[cfg(feature = "llm")]
    pub async fn with_generation(mut self, id: &str) -> Result<Self, ae_types::LlmError> {
        let model = ae_llm::CpuModel::load(id).await?;
        self.generated = true;
        self.reader = Arc::new(ae_reader::LlmReader::new(Arc::new(model)));
        Ok(self)
    }

    /// Load the pinned MiniLM bundle before serving queries.
    #[cfg(feature = "embed")]
    pub async fn with_embeddings(mut self, dir: PathBuf) -> Result<Self, Error> {
        self.semantic = Some(ae_embed::MiniLm::load(dir).await?);
        Ok(self)
    }

    /// Loaded document titles, empty in remote mode.
    pub fn titles(&self) -> &[String] {
        &self.titles
    }

    /// Name of the configured source.
    pub fn source(&self) -> &'static str {
        self.mode
    }

    /// Explicitly opt into a remote adapter, or automatic source selection.
    pub fn remote(name: &str) -> Option<Self> {
        let mode = [
            "wikipedia",
            "auto",
            "github",
            "wikidata",
            "arxiv",
            "docs",
            "stackexchange",
            "hackernews",
        ]
        .into_iter()
        .find(|n| *n == name)?;
        Some(Self {
            mode,
            ..Self::wikipedia()
        })
    }

    async fn question_client(&self) -> Result<FetchClient, Error> {
        Ok(self
            .client
            .get_or_try_init(|| async {
                tokio::task::spawn_blocking(|| FetchClient::new(cache_config()))
                    .await?
                    .map_err(Error::from)
            })
            .await?
            .for_question())
    }

    async fn remote_documents(
        &self,
        q: &ae_types::Query,
    ) -> Result<(Vec<String>, Vec<Document>), Error> {
        let client = Arc::new(self.question_client().await?);
        let adapters = ae_sources::all_adapters(&Default::default());
        let available = adapters.iter().map(|a| a.id()).collect::<Vec<_>>();
        let mut ids = if self.mode == "auto" {
            ae_query::select_sources(q, &available)
        } else {
            vec![self.mode.into()]
        };
        ids.truncate(3);
        let mut jobs = tokio::task::JoinSet::new();
        for (order, id) in ids.iter().enumerate() {
            if let Some(adapter) = adapters.iter().find(|a| a.id() == *id).cloned() {
                let fx = client.clone();
                let mut query = q.clone();
                if id == "wikipedia" {
                    query.search_query = ae_query::encyclopedia_search(q);
                }
                jobs.spawn(async move { (order, adapter.fetch(&query, fx.as_ref()).await) });
            }
        }
        let mut batches = std::collections::BTreeMap::new();
        // Explicit arXiv reads allow time for a single polite retry. Fan-out stays at three seconds.
        let budget_ms = if self.mode == "arxiv" { 5800 } else { 3000 };
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(budget_ms);
        while let Ok(Some(job)) = tokio::time::timeout_at(deadline, jobs.join_next()).await {
            match job? {
                (i, Ok(batch)) => {
                    batches.insert(i, batch);
                }
                (_, Err(e)) if ids.len() == 1 => return Err(e.into()),
                (_, Err(e)) => tracing::warn!(error=%e,"source unavailable"),
            }
        }
        jobs.abort_all();
        if batches.is_empty() {
            return Err(Error::Unavailable);
        }
        Ok((ids, batches.into_values().flatten().collect()))
    }

    /// Analyze, retrieve and read a question.
    pub async fn ask(&self, question: &str) -> Result<ResultSet, Error> {
        self.ask_in(question, None).await
    }

    /// Limit retrieval to an optional index into the loaded titles.
    pub async fn ask_in(
        &self,
        question: &str,
        document: Option<usize>,
    ) -> Result<ResultSet, Error> {
        let range = document
            .map(|id| self.ranges.get(id).cloned().ok_or(Error::UnknownDocument))
            .transpose()?;
        let start = Instant::now();
        let q = ae_query::analyze(question.trim());
        let mut timings = Timings::default();
        let mut tried = vec![self.source().into()];
        let passages = if let Some(snapshot) = &self.local {
            snapshot.clone()
        } else {
            let (ids, docs) = self.remote_documents(&q).await?;
            tried = ids;
            tokio::task::spawn_blocking(move || Arc::new(split(&docs))).await?
        };
        timings
            .stages_ms
            .insert("prepare".into(), duration_ms(start.elapsed()));
        let rank = Instant::now();
        let limit = 5;
        #[cfg(feature = "embed")]
        let limit = if self.semantic.is_some() { 50 } else { limit };
        let weights = self.weights.clone();
        let (q, evidence) = tokio::task::spawn_blocking(move || {
            let mut passages = passages;
            if !weights.is_empty() {
                for p in Arc::make_mut(&mut passages) {
                    if let Some(weight) = weights.get(&p.source) {
                        p.prior *= weight;
                    }
                }
            }
            let ranked =
                HybridRanker.rank(&passages[range.unwrap_or(0..passages.len())], &q, limit);
            (q, ranked)
        })
        .await?;
        timings
            .stages_ms
            .insert("rank".into(), duration_ms(rank.elapsed()));
        #[cfg(feature = "embed")]
        let evidence = if let Some(model) = &self.semantic {
            let begin = Instant::now();
            let ranked = model.try_rerank(evidence, &q, 5).await?;
            timings
                .stages_ms
                .insert("embed".into(), duration_ms(begin.elapsed()));
            ranked
        } else {
            evidence
        };
        let read = Instant::now();
        let mut answer = if evidence.is_empty() {
            not_found_answer(vec![], Timings::default())
        } else {
            self.reader.read(&q, &evidence, &mut NoopSink).await?
        };
        timings
            .stages_ms
            .insert("read".into(), duration_ms(read.elapsed()));
        if self.generated && !answer.citations.is_empty() {
            let begin = Instant::now();
            let passages = evidence.clone();
            #[cfg(feature = "embed")]
            let semantic = self.semantic.clone();
            answer = tokio::task::spawn_blocking(move || {
                #[cfg(feature = "embed")]
                if let Some(model) = semantic {
                    return ae_verify::Grounded.verify_with(answer, &passages, |claim, p| {
                        Some(model.similarity(claim, p).unwrap_or(0.))
                    });
                }
                ae_types::Verifier::verify(&ae_verify::Grounded, answer, &passages)
            })
            .await?;
            timings
                .stages_ms
                .insert("verify".into(), duration_ms(begin.elapsed()));
        }
        timings.stages_ms.append(&mut answer.timings.stages_ms);
        timings.total_ms = duration_ms(start.elapsed());
        answer.timings = timings;
        answer.sources_tried = tried;
        Ok(ResultSet { answer, evidence })
    }
}

impl Engine {
    /// Read a public URL through the same bounded client. Local engines deny requests.
    pub async fn fetch_url(&self, url: &str) -> Result<ae_types::FetchResponse, Error> {
        if self.local.is_some() {
            return Err(
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, "local mode").into(),
            );
        }
        let client = self.question_client().await?;
        let r = client.get(ae_fetch::FetchRequest::new(url)).await?;
        Ok(ae_types::FetchResponse {
            url: r.url,
            status: r.status,
            content_type: r.content_type,
            body: r.body,
        })
    }
}

fn cache_config() -> FetchConfig {
    FetchConfig {
        cache_dir: std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .map(|p| p.join("polymath")),
        ..Default::default()
    }
}
/// Remove the user's HTTP response cache. Feedback and models are preserved.
pub async fn clear_cache() -> Result<(), Error> {
    Ok(ae_fetch::clear_cache(&cache_config()).await?)
}

/// Explicit GGUF bundle management for client applications.
#[cfg(feature = "llm")]
pub mod models {
    pub use ae_llm::{catalog, lookup};
}
