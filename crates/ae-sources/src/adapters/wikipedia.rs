//! Wikipedia adapter using the MediaWiki API.

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use futures::stream::{self, StreamExt};
use serde_json::Value;
use url::Url;

use crate::util::{parse_error, url_error};

const API: &str = "https://en.wikipedia.org/w/api.php";

/// Wikipedia source adapter.
///
/// Uses MediaWiki search then fetches plain-text extracts for each hit.
#[derive(Debug, Clone)]
pub struct WikipediaAdapter {
    hits: usize,
}

impl WikipediaAdapter {
    /// Creates a new adapter requesting up to `hits` search results.
    pub fn new(hits: usize) -> Self {
        Self { hits: hits.max(1) }
    }

    /// Returns the configured hit count.
    pub fn hits(&self) -> usize {
        self.hits
    }

    fn search_url(&self, q: &Query) -> Result<Url, SourceError> {
        let mut url = Url::parse(API).map_err(|e| url_error("wikipedia search url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("action", "query");
            qp.append_pair("list", "search");
            qp.append_pair("format", "json");
            qp.append_pair("srlimit", &self.hits.to_string());
            qp.append_pair("srsearch", &q.search_query);
        }
        Ok(url)
    }

    fn extract_url(title: &str) -> Result<Url, SourceError> {
        let mut url = Url::parse(API).map_err(|e| url_error("wikipedia extract url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("action", "query");
            qp.append_pair("prop", "extracts");
            qp.append_pair("explaintext", "1");
            qp.append_pair("redirects", "1");
            qp.append_pair("format", "json");
            qp.append_pair("titles", title);
        }
        Ok(url)
    }

    fn page_url(title: &str) -> Result<Url, SourceError> {
        let mut url = Url::parse("https://en.wikipedia.org/wiki/")
            .map_err(|e| url_error("wikipedia page base url", e))?;
        let replaced = title.replace(' ', "_");
        // Encode path segment safely.
        url.path_segments_mut()
            .map_err(|_| SourceError::Other("wikipedia base url cannot be a base".into()))?
            .pop_if_empty()
            .push(&replaced);
        Ok(url)
    }

    fn parse_search_titles(body: &[u8]) -> Result<Vec<String>, SourceError> {
        let v: Value =
            serde_json::from_slice(body).map_err(|e| parse_error("wikipedia search json", e))?;
        let search = v
            .get("query")
            .and_then(|q| q.get("search"))
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for item in search {
            if let Some(title) = item.get("title").and_then(|t| t.as_str()) {
                if !title.is_empty() {
                    out.push(title.to_string());
                }
            }
        }
        Ok(out)
    }

    fn parse_extract(body: &[u8]) -> Result<Option<(String, String)>, SourceError> {
        let v: Value =
            serde_json::from_slice(body).map_err(|e| parse_error("wikipedia extract json", e))?;
        let pages = v
            .get("query")
            .and_then(|q| q.get("pages"))
            .and_then(|p| p.as_object());
        let Some(pages) = pages else {
            return Ok(None);
        };
        for (_k, page) in pages {
            let title = page
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            let extract = page
                .get("extract")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            if !extract.trim().is_empty() && !title.is_empty() {
                return Ok(Some((title, extract)));
            }
        }
        Ok(None)
    }

    async fn fetch_one(
        &self,
        title: String,
        fx: &dyn Fetcher,
    ) -> Result<Option<Document>, SourceError> {
        let url = Self::extract_url(&title)?;
        let resp = fx
            .get(FetchRequest {
                url: url.into(),
                accept: None,
            })
            .await
            .map_err(SourceError::from)?;
        let Some((resolved_title, text)) = Self::parse_extract(&resp.body)? else {
            return Ok(None);
        };
        let page_url = Self::page_url(&resolved_title)?;
        Ok(Some(Document {
            title: resolved_title,
            url: page_url.into(),
            text,
            source: self.id(),
            fetched_at: SystemTime::now(),
            meta: DocMeta {
                votes: None,
                accepted: false,
                license: Some("CC BY-SA 4.0".to_string()),
                lang: Some("en".to_string()),
                ..Default::default()
            },
        }))
    }
}

impl Default for WikipediaAdapter {
    fn default() -> Self {
        Self { hits: 5 }
    }
}

#[async_trait]
impl SourceAdapter for WikipediaAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("wikipedia")
    }

    fn best_for(&self) -> &'static [QuestionType] {
        &[
            QuestionType::Definition,
            QuestionType::Fact,
            QuestionType::Why,
            QuestionType::Comparison,
        ]
    }

    async fn fetch(&self, q: &Query, fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError> {
        let search_url = self.search_url(q)?;
        let resp = fx
            .get(FetchRequest {
                url: search_url.into(),
                accept: None,
            })
            .await
            .map_err(SourceError::from)?;
        let titles = Self::parse_search_titles(&resp.body)?;

        let mut docs = Vec::new();
        let mut stream = stream::iter(titles.into_iter().map(|title| {
            async move {
                match self.fetch_one(title.clone(), fx).await {
                    Ok(doc) => doc,
                    Err(e) => {
                        tracing::warn!(source = "wikipedia", title = %title, error = %e, "skipping wikipedia page");
                        None
                    }
                }
            }
        }))
        .buffer_unordered(3);

        while let Some(item) = stream.next().await {
            if let Some(doc) = item {
                docs.push(doc);
            }
        }
        Ok(docs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::FakeFetcher;

    fn query(raw: &str) -> Query {
        Query {
            raw: raw.to_string(),
            keywords: raw.split_whitespace().map(|s| s.to_lowercase()).collect(),
            search_query: raw.to_string(),
            qtype: QuestionType::Definition,
            rewrites: Vec::new(),
            entities: Vec::new(),
        }
    }

    #[tokio::test]
    async fn builds_java_parity_urls() {
        let adapter = WikipediaAdapter::new(5);
        let q = query("rust programming language");
        let url = adapter.search_url(&q).unwrap();
        let s = url.as_str();
        assert!(s.starts_with("https://en.wikipedia.org/w/api.php?"));
        assert!(s.contains("action=query"));
        assert!(s.contains("list=search"));
        assert!(s.contains("format=json"));
        assert!(s.contains("srlimit=5"));
        assert!(s.contains("srsearch=rust+programming+language"));

        let extract = WikipediaAdapter::extract_url("Rust (programming language)").unwrap();
        let e = extract.as_str();
        assert!(e.contains("prop=extracts"));
        assert!(e.contains("explaintext=1"));
        assert!(e.contains("redirects=1"));
        assert!(e.contains("format=json"));
        assert!(e.contains("titles=Rust+%28programming+language%29"));

        let page = WikipediaAdapter::page_url("Rust (programming language)").unwrap();
        assert_eq!(
            page.as_str(),
            "https://en.wikipedia.org/wiki/Rust_(programming_language)"
        );
    }

    #[tokio::test]
    async fn fetches_and_parses_fixture() {
        let fx = FakeFetcher::from_pairs([
            (
                "list=search",
                include_str!("../../fixtures/wikipedia_search.json"),
            ),
            (
                "prop=extracts",
                include_str!("../../fixtures/wikipedia_extracts.json"),
            ),
        ]);
        let adapter = WikipediaAdapter::new(2);
        let docs = adapter.fetch(&query("rust"), &fx).await.unwrap();
        assert!(fx.calls().iter().any(|url| url.contains("prop=extracts")));
        assert!(!docs.is_empty());
        let d = &docs[0];
        assert_eq!(d.source.as_str(), "wikipedia");
        assert!(d.url.as_str().starts_with("https://en.wikipedia.org/wiki/"));
        assert_eq!(d.meta.license.as_deref(), Some("CC BY-SA 4.0"));
        assert!(!d.text.is_empty());
    }
}
