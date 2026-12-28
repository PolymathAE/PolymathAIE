#![forbid(unsafe_code)]
//! Core data types, error enums, and trait definitions for the answer engine.
//!
//! This crate is dependency-light and contains no business logic.
//!
//! ```
//! use ae_types::{not_found_answer, Status, Timings};
//! let result = not_found_answer(vec!["local".into()], Timings::default());
//! assert_eq!(result.status, Status::NotFound);
//! assert!(result.citations.is_empty());
//! assert_eq!(result.confidence, 0.0);
//! ```

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};
use thiserror::Error;

/// URL type re-exported as a simple string newtype-free alias for API clarity.
pub use std::string::String as UrlString;

/// Source identifier (e.g. "wikipedia", "stackexchange").
pub type SourceId = String;
/// Stable passage identifier.
pub type PassageId = String;

/// Question category used for routing and reader strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionType {
    /// "What is X?" / definitional.
    Definition,
    /// Procedural / how-to.
    HowTo,
    /// Comparison between alternatives.
    Comparison,
    /// Causal / why.
    Why,
    /// Fact lookup.
    Fact,
    /// Error / troubleshooting.
    Error,
    /// Recent / time-sensitive.
    Recent,
}

/// Analyzed user query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    /// Original user question.
    pub raw: String,
    /// Lowercased keywords with stop-words removed; code tokens preserved.
    pub keywords: Vec<String>,
    /// Query string sent to search backends.
    pub search_query: String,
    /// Detected question type.
    pub qtype: QuestionType,
    /// 0..=3 alternative search strings.
    pub rewrites: Vec<String>,
    /// Names, quoted strings, identifiers (e.g. "pom.xml").
    pub entities: Vec<String>,
}

/// Document metadata.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DocMeta {
    /// Optional vote/score signal.
    pub votes: Option<i64>,
    /// Whether this is an accepted answer.
    pub accepted: bool,
    /// License identifier or notice.
    pub license: Option<String>,
    /// Language tag.
    pub lang: Option<String>,
    /// Extra metadata.
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

/// A fetched document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Document title.
    pub title: String,
    /// Canonical source URL.
    pub url: String,
    /// Plain-text content.
    pub text: String,
    /// Source adapter id.
    pub source: SourceId,
    /// Fetch time.
    pub fetched_at: SystemTime,
    /// Metadata.
    pub meta: DocMeta,
}

/// Passage kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassageKind {
    /// Prose paragraph.
    Prose,
    /// Code block.
    Code,
    /// Table.
    Table,
    /// List.
    List,
}

/// A passage extracted from a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passage {
    /// Stable id.
    pub id: PassageId,
    /// Document title.
    pub doc_title: String,
    /// Source URL.
    pub url: String,
    /// Passage text.
    pub text: String,
    /// Source adapter id.
    pub source: SourceId,
    /// 0-based index within document.
    pub index: u32,
    /// Kind.
    pub kind: PassageKind,
    /// Nearest heading.
    pub heading: Option<String>,
    /// Source/query-independent prior.
    pub prior: f32,
}

/// A scored passage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    /// The passage.
    pub passage: Passage,
    /// Retrieval score (higher is better).
    pub score: f32,
}

/// Answer status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Supported answer.
    Ok,
    /// No supported answer found.
    NotFound,
    /// Answer exists but support is weak/conflicted.
    LowConfidence,
}

/// A citation to evidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Citation {
    /// 1-based reference to the ranked evidence item shown to the reader.
    pub passage_ref: u32,
    /// Source URL.
    pub url: String,
    /// Source title.
    pub title: String,
    /// Quoted supporting span.
    pub quote: String,
}

/// Timing breakdown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timings {
    /// Total time in milliseconds.
    pub total_ms: u64,
    /// Per-stage milliseconds.
    #[serde(default)]
    pub stages_ms: BTreeMap<String, u64>,
}

/// Final answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// Answer text.
    pub text: String,
    /// Citations.
    pub citations: Vec<Citation>,
    /// Status.
    pub status: Status,
    /// Confidence in [0, 1].
    pub confidence: f32,
    /// Sources attempted.
    pub sources_tried: Vec<SourceId>,
    /// Timing info.
    pub timings: Timings,
}

/// Prompt passed to an LLM backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    /// System instruction.
    pub system: String,
    /// User/content prompt.
    pub user: String,
}

/// Generation parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenParams {
    /// Sampling temperature.
    pub temperature: f32,
    /// Max tokens to generate, if supported.
    pub max_tokens: Option<u32>,
}

impl Default for GenParams {
    fn default() -> Self {
        Self {
            temperature: 0.0,
            max_tokens: None,
        }
    }
}

/// Model metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Model name/id.
    pub name: String,
    /// Quantization label, if any.
    pub quantization: Option<String>,
    /// Context length.
    pub context_length: Option<u32>,
    /// Approximate RAM usage in MB.
    pub approx_ram_mb: Option<u32>,
}

/// Sink for streamed tokens.
pub trait TokenSink: Send {
    /// Push a token/chunk.
    fn push(&mut self, token: &str);
}

impl TokenSink for String {
    fn push(&mut self, token: &str) {
        self.push_str(token);
    }
}

/// A no-op token sink.
#[derive(Debug, Default)]
pub struct NoopSink;

impl TokenSink for NoopSink {
    fn push(&mut self, _token: &str) {}
}

/// Fetch request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchRequest {
    /// URL to fetch.
    pub url: String,
    /// Optional accept header.
    pub accept: Option<String>,
}

/// Fetch response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchResponse {
    /// Final URL.
    pub url: String,
    /// HTTP status code.
    pub status: u16,
    /// Content type.
    pub content_type: Option<String>,
    /// Body bytes (UTF-8 lossy at adapter boundary if needed).
    pub body: Vec<u8>,
}

/// Fetch errors.
#[derive(Debug, Error)]
pub enum FetchError {
    /// Request was invalid.
    #[error("invalid fetch request: {0}")]
    Invalid(String),
    /// Network/transport failure.
    #[error("network error: {0}")]
    Network(String),
    /// Policy denied (SSRF, robots, budget, etc.).
    #[error("fetch denied: {0}")]
    Denied(String),
    /// Non-success status.
    #[error("http status {0}")]
    Status(u16),
}

/// Source adapter errors.
#[derive(Debug, Error)]
pub enum SourceError {
    /// Fetch failed.
    #[error("fetch: {0}")]
    Fetch(#[from] FetchError),
    /// Parse/adapter error.
    #[error("source parse error: {0}")]
    Parse(String),
    /// Other.
    #[error("{0}")]
    Other(String),
}

/// Reader errors.
#[derive(Debug, Error)]
pub enum ReadError {
    /// No evidence was available.
    #[error("no evidence")]
    NoEvidence,
    /// Backend failure.
    #[error("backend error: {0}")]
    Backend(String),
    /// Other.
    #[error("{0}")]
    Other(String),
}

/// LLM backend errors.
#[derive(Debug, Error)]
pub enum LlmError {
    /// Network/transport.
    #[error("network error: {0}")]
    Network(String),
    /// Invalid response.
    #[error("invalid response: {0}")]
    InvalidResponse(String),
    /// Backend reported error.
    #[error("backend error: {0}")]
    Backend(String),
}

/// Fetcher abstraction used by source adapters.
#[async_trait::async_trait]
pub trait Fetcher: Send + Sync {
    /// Perform a safe HTTP GET.
    async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError>;
}

/// Source adapter.
#[async_trait::async_trait]
pub trait SourceAdapter: Send + Sync {
    /// Adapter id.
    fn id(&self) -> SourceId;
    /// Question types this source is best for.
    fn best_for(&self) -> &'static [QuestionType];
    /// Fetch documents for a query.
    async fn fetch(&self, q: &Query, fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError>;
}

/// Router selects sources.
pub trait Router: Send + Sync {
    /// Select source ids.
    fn select(&self, q: &Query) -> Vec<SourceId>;
}

/// Passage splitter.
pub trait Splitter: Send + Sync {
    /// Split a document into passages.
    fn split(&self, d: &Document) -> Vec<Passage>;
}

/// Ranker.
pub trait Ranker: Send + Sync {
    /// Rank passages for query, returning top k.
    fn rank(&self, ps: &[Passage], q: &Query, k: usize) -> Vec<Scored>;
}

/// Reranker.
#[async_trait::async_trait]
pub trait Reranker: Send + Sync {
    /// Rerank scored passages, returning top k.
    async fn rerank(&self, input: Vec<Scored>, q: &Query, k: usize) -> Vec<Scored>;
}

/// Reader produces an answer from evidence.
#[async_trait::async_trait]
pub trait Reader: Send + Sync {
    /// Read evidence and stream answer tokens.
    async fn read(
        &self,
        q: &Query,
        top: &[Scored],
        out: &mut dyn TokenSink,
    ) -> Result<Answer, ReadError>;
}

/// LLM backend.
#[async_trait::async_trait]
pub trait LlmBackend: Send + Sync {
    /// Generate completion text, pushing chunks to sink.
    async fn generate(
        &self,
        prompt: &Prompt,
        params: &GenParams,
        out: &mut dyn TokenSink,
    ) -> Result<(), LlmError>;
    /// Model metadata.
    fn info(&self) -> ModelInfo;
}

/// Verifier checks answer support.
pub trait Verifier: Send + Sync {
    /// Verify and possibly weaken/reject an answer.
    fn verify(&self, a: Answer, evidence: &[Scored]) -> Answer;
}

/// Helper to make a default not-found answer.
pub fn not_found_answer(sources_tried: Vec<SourceId>, timings: Timings) -> Answer {
    Answer {
        text: "NOT_FOUND".to_string(),
        citations: Vec::new(),
        status: Status::NotFound,
        confidence: 0.0,
        sources_tried,
        timings,
    }
}

/// Helper to clamp confidence into [0,1].
pub fn clamp_confidence(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// Helper to build a duration in ms.
pub fn duration_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}
