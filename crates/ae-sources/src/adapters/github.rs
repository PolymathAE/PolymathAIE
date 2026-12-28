//! GitHub issues search adapter.

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::util::{parse_error, url_error};

/// GitHub issues/discussions search adapter.
#[derive(Debug, Clone, Default)]
pub struct GithubAdapter;

#[async_trait]
impl SourceAdapter for GithubAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("github")
    }
    fn best_for(&self) -> &'static [QuestionType] {
        &[QuestionType::Error, QuestionType::HowTo, QuestionType::Fact]
    }
    async fn fetch(&self, q: &Query, fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError> {
        let mut url = Url::parse("https://api.github.com/search/issues")
            .map_err(|e| url_error("github url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("q", &format!("{} is:issue", q.search_query));
            qp.append_pair("per_page", "5");
        }
        let resp = fx
            .get(FetchRequest {
                url: url.into(),
                accept: None,
            })
            .await
            .map_err(SourceError::from)?;
        let v: Value =
            serde_json::from_slice(&resp.body).map_err(|e| parse_error("github json", e))?;
        let items = v
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        let mut docs = Vec::new();
        for item in items {
            let title = item
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or("GitHub issue");
            let body = item.get("body").and_then(|x| x.as_str()).unwrap_or("");
            let link = item
                .get("html_url")
                .and_then(|x| x.as_str())
                .unwrap_or("https://github.com/");
            let url =
                Url::parse(link).unwrap_or_else(|_| Url::parse("https://github.com/").unwrap());
            let text = if body.trim().is_empty() {
                title.to_string()
            } else {
                format!("{title}\n\n{body}")
            };
            docs.push(Document {
                title: title.to_string(),
                url: url.into(),
                text,
                source: self.id(),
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
        Ok(docs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::FakeFetcher;
    fn q() -> Query {
        Query {
            raw: "rust panic".into(),
            keywords: vec!["rust".into()],
            search_query: "rust panic".into(),
            qtype: QuestionType::Error,
            rewrites: vec![],
            entities: vec![],
        }
    }
    #[tokio::test]
    async fn parses_fixture() {
        let fx = FakeFetcher::from_pairs([(
            "api.github.com/search/issues",
            include_str!("../../fixtures/github_search.json"),
        )]);
        let docs = GithubAdapter.fetch(&q(), &fx).await.unwrap();
        assert!(fx.calls()[0].contains("is%3Aissue"));
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].source.as_str(), "github");
    }
}
