//! Documentation search adapter (MDN and crates.io endpoints).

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

    fn crates_url(q: &Query) -> Result<Url, SourceError> {
        let mut url = Url::parse("https://crates.io/api/v1/crates")
            .map_err(|e| url_error("crates.io url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("q", &q.search_query);
            qp.append_pair("per_page", "5");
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
            if !mdn_url.starts_with('/') {
                continue;
            }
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

    fn parse_crates(body: &[u8]) -> Result<Vec<Document>, SourceError> {
        // crates.io returns {"crates":[{"name":..,"description":..}]}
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
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                continue;
            }
            let desc = c.get("description").and_then(|x| x.as_str()).unwrap_or("");
            let url = Url::parse(&format!("https://crates.io/crates/{name}"))
                .unwrap_or_else(|_| Url::parse("https://docs.rs/").unwrap());
            let text = if desc.is_empty() {
                continue;
            } else {
                format!("{name}: {desc}")
            };
            out.push(Document {
                title: format!("crates.io: {name}"),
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
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(2800);
        let search = |url: Url| {
            tokio::time::timeout_at(
                deadline,
                fx.get(FetchRequest {
                    url: url.into(),
                    accept: None,
                }),
            )
        };
        let (mdn, crates) = tokio::join!(search(Self::mdn_url(q)?), search(Self::crates_url(q)?));
        let mut available = false;
        for (result, parse) in [
            (
                mdn,
                Self::parse_mdn as fn(&[u8]) -> Result<Vec<Document>, SourceError>,
            ),
            (crates, Self::parse_crates),
        ] {
            if let Ok(Ok(response)) = result {
                if let Ok(docs) = parse(&response.body) {
                    available = true;
                    out.extend(docs);
                }
            }
        }
        if !available {
            return Err(SourceError::Other(
                "documentation services unavailable".into(),
            ));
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
                "crates.io/api/v1/crates",
                "{\"crates\":[{\"name\":\"serde\",\"description\":\"A serialization framework\"}]}",
            ),
        ]);
        let docs = DocsAdapter.fetch(&q(), &fx).await.unwrap();
        assert!(docs
            .iter()
            .any(|d| d.url.as_str().contains("developer.mozilla.org")));
        assert!(docs.iter().any(|d| d.url.as_str().contains("crates.io")));
    }
    #[tokio::test]
    async fn empty_results_are_not_evidence() {
        let fx = FakeFetcher::from_pairs([("developer.mozilla.org", "{}"), ("crates.io", "{}")]);
        assert!(DocsAdapter.fetch(&q(), &fx).await.unwrap().is_empty());
    }
}
