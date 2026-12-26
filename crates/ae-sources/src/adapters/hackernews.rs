//! Hacker News adapter via Algolia search API.

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::util::{parse_error, url_error};

/// Hacker News adapter.
#[derive(Debug, Clone, Default)]
pub struct HackerNewsAdapter;

#[async_trait]
impl SourceAdapter for HackerNewsAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("hackernews")
    }
    fn best_for(&self) -> &'static [QuestionType] {
        &[
            QuestionType::Recent,
            QuestionType::Why,
            QuestionType::Comparison,
        ]
    }
    async fn fetch(&self, q: &Query, fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError> {
        let mut url = Url::parse("https://hn.algolia.com/api/v1/search")
            .map_err(|e| url_error("hn url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("query", &q.search_query);
            qp.append_pair("tags", "story");
            qp.append_pair("hitsPerPage", "5");
        }
        let resp = fx
            .get(FetchRequest {
                url: url.into(),
                accept: None,
            })
            .await
            .map_err(SourceError::from)?;
        let v: Value = serde_json::from_slice(&resp.body).map_err(|e| parse_error("hn json", e))?;
        let hits = v
            .get("hits")
            .and_then(|h| h.as_array())
            .cloned()
            .unwrap_or_default();
        let mut docs = Vec::new();
        for hit in hits {
            let title = hit
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or("Hacker News story");
            let story_text = hit.get("story_text").and_then(|x| x.as_str()).unwrap_or("");
            let link = hit
                .get("url")
                .and_then(|x| x.as_str())
                .or_else(|| {
                    hit.get("objectID")
                        .and_then(|x| x.as_str())
                        .map(|_| "https://news.ycombinator.com/")
                })
                .unwrap_or("https://news.ycombinator.com/");
            let object_id = hit.get("objectID").and_then(|x| x.as_str());
            let page_url = if hit.get("url").and_then(|x| x.as_str()).is_some() {
                Url::parse(link)
                    .unwrap_or_else(|_| Url::parse("https://news.ycombinator.com/").unwrap())
            } else if let Some(id) = object_id {
                Url::parse(&format!("https://news.ycombinator.com/item?id={id}"))
                    .unwrap_or_else(|_| Url::parse("https://news.ycombinator.com/").unwrap())
            } else {
                Url::parse("https://news.ycombinator.com/").unwrap()
            };
            let points = hit.get("points").and_then(|x| x.as_i64());
            let text = if story_text.trim().is_empty() {
                title.to_string()
            } else {
                format!("{title}\n\n{story_text}")
            };
            docs.push(Document {
                title: title.to_string(),
                url: page_url.into(),
                text,
                source: self.id(),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: points,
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
            raw: "rust".into(),
            keywords: vec!["rust".into()],
            search_query: "rust".into(),
            qtype: QuestionType::Recent,
            rewrites: vec![],
            entities: vec![],
        }
    }
    #[tokio::test]
    async fn parses_fixture() {
        let fx = FakeFetcher::from_pairs([(
            "hn.algolia.com/api/v1/search",
            include_str!("../../fixtures/hackernews_search.json"),
        )]);
        let docs = HackerNewsAdapter.fetch(&q(), &fx).await.unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].meta.votes, Some(1000));
    }
}
