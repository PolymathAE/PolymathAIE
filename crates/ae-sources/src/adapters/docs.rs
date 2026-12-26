//! Documentation search adapter (MDN/docs.rs style endpoints).

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::util::{parse_error, url_error};

/// Documentation adapter that queries known public doc search endpoints.
#[derive(Debug, Clone, Default)]
pub struct DocsAdapter;

impl DocsAdapter {
    fn mdn_url(q: &Query) -> Result<Url, SourceError> {
        let mut url = Url::parse("https://developer.mozilla.org/api/v1/search")
            .map_err(|e| url_error("mdn url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("q", &q.search_query);
            qp.append_pair("size", "5");
        }
        Ok(url)
    }

    fn docs_rs_url(q: &Query) -> Result<Url, SourceError> {
        let mut url = Url::parse("https://docs.rs/releases/search")
            .map_err(|e| url_error("docs.rs url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("query", &q.search_query);
            qp.append_pair("i-am-feeling-lucky", "0");
        }
        Ok(url)
    }

    fn parse_mdn(body: &[u8]) -> Result<Vec<Document>, SourceError> {
        let v: Value = serde_json::from_slice(body).map_err(|e| parse_error("mdn json", e))?;
        let docs = v
            .get("documents")
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for d in docs {
            let title = d.get("title").and_then(|x| x.as_str()).unwrap_or("MDN doc");
            let summary = d.get("summary").and_then(|x| x.as_str()).unwrap_or("");
            let mdn_url = d.get("mdn_url").and_then(|x| x.as_str()).unwrap_or("/");
            let url = Url::parse(&format!("https://developer.mozilla.org{mdn_url}"))
                .unwrap_or_else(|_| Url::parse("https://developer.mozilla.org/").unwrap());
            let text = if summary.is_empty() {
                title.to_string()
            } else {
                format!("{title}\n\n{summary}")
            };
            out.push(Document {
                title: title.to_string(),
                url: url.into(),
                text,
                source: SourceId::from("docs"),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: None,
                    accepted: false,
                    license: Some("CC-BY-SA 2.5".to_string()),
                    lang: Some("en".to_string()),
                    ..Default::default()
                },
            });
        }
        Ok(out)
    }

    fn parse_docs_rs(body: &[u8], q: &Query) -> Result<Vec<Document>, SourceError> {
        // docs.rs search may return JSON or HTML; handle JSON shape {"crates":[{"name":..,"description":..}]}
        let v: Value = match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(_) => return Ok(vec![]),
        };
        let crates = v
            .get("crates")
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for c in crates.into_iter().take(5) {
            let name = c.get("name").and_then(|x| x.as_str()).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let desc = c.get("description").and_then(|x| x.as_str()).unwrap_or("");
            let url = Url::parse(&format!("https://docs.rs/{name}/latest/{name}/"))
                .unwrap_or_else(|_| Url::parse("https://docs.rs/").unwrap());
            let text = if desc.is_empty() {
                format!("Rust crate {name} documentation")
            } else {
                format!("{name}: {desc}")
            };
            out.push(Document {
                title: format!("docs.rs: {name}"),
                url: url.into(),
                text,
                source: SourceId::from("docs"),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: None,
                    accepted: false,
                    license: None,
                    lang: Some("en".to_string()),
                    ..Default::default()
                },
            });
        }
        // If nothing parsed, return a fallback doc pointing at docs.rs search page (no panic).
        if out.is_empty() {
            let mut search = Url::parse("https://docs.rs/releases/search")
                .map_err(|e| url_error("docs.rs url", e))?;
            search
                .query_pairs_mut()
                .append_pair("query", &q.search_query);
            out.push(Document {
                title: format!("docs.rs search: {}", q.search_query),
                url: search.into(),
                text: format!("Search results for '{}' on docs.rs.", q.search_query),
                source: SourceId::from("docs"),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: None,
                    accepted: false,
                    license: None,
                    lang: Some("en".to_string()),
                    ..Default::default()
                },
            });
        }
        Ok(out)
    }
}

#[async_trait]
impl SourceAdapter for DocsAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("docs")
    }
    fn best_for(&self) -> &'static [QuestionType] {
        &[
            QuestionType::HowTo,
            QuestionType::Definition,
            QuestionType::Fact,
            QuestionType::Error,
        ]
    }
    async fn fetch(&self, q: &Query, fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError> {
        let mut out = Vec::new();
        // Try MDN
        let mdn = Self::mdn_url(q)?;
        match fx
            .get(FetchRequest {
                url: mdn.into(),
                accept: None,
            })
            .await
        {
            Ok(resp) => match Self::parse_mdn(&resp.body) {
                Ok(mut docs) => out.append(&mut docs),
                Err(e) => tracing::warn!(error = %e, "mdn parse failed"),
            },
            Err(e) => tracing::warn!(error = %e, "mdn fetch failed"),
        }
        // Try docs.rs
        let drs = Self::docs_rs_url(q)?;
        match fx
            .get(FetchRequest {
                url: drs.into(),
                accept: None,
            })
            .await
        {
            Ok(resp) => match Self::parse_docs_rs(&resp.body, q) {
                Ok(mut docs) => out.append(&mut docs),
                Err(e) => tracing::warn!(error = %e, "docs.rs parse failed"),
            },
            Err(e) => tracing::warn!(error = %e, "docs.rs fetch failed"),
        }
        // Fallback to a static MDN/docs.oracle link if nothing
        if out.is_empty() {
            let url = Url::parse("https://developer.mozilla.org/")
                .map_err(|e| url_error("mdn fallback", e))?;
            out.push(Document {
                title: "MDN Web Docs".to_string(),
                url: url.into(),
                text: "MDN Web Docs provides documentation for web technologies.".to_string(),
                source: self.id(),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: None,
                    accepted: false,
                    license: Some("CC-BY-SA 2.5".to_string()),
                    lang: Some("en".to_string()),
                    ..Default::default()
                },
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::FakeFetcher;
    fn q() -> Query {
        Query {
            raw: "Array".into(),
            keywords: vec!["array".into()],
            search_query: "Array".into(),
            qtype: QuestionType::Definition,
            rewrites: vec![],
            entities: vec![],
        }
    }
    #[tokio::test]
    async fn parses_mdn_fixture() {
        let fx = FakeFetcher::from_pairs([
            (
                "developer.mozilla.org/api/v1/search",
                include_str!("../../fixtures/docs_mdn.json"),
            ),
            (
                "docs.rs/releases/search",
                "{\"crates\":[{\"name\":\"serde\",\"description\":\"A serialization framework\"}]}",
            ),
        ]);
        let docs = DocsAdapter.fetch(&q(), &fx).await.unwrap();
        assert!(docs
            .iter()
            .any(|d| d.url.as_str().contains("developer.mozilla.org")));
        assert!(docs.iter().any(|d| d.url.as_str().contains("docs.rs")));
    }
}
