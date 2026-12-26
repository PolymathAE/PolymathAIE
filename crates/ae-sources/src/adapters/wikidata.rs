//! Wikidata adapter using the wbsearchentities and wbgetentities APIs.

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::util::{parse_error, url_error};

const API: &str = "https://www.wikidata.org/w/api.php";

/// Wikidata source adapter.
#[derive(Debug, Clone, Default)]
pub struct WikidataAdapter {
    limit: usize,
}

impl WikidataAdapter {
    /// Creates a new adapter with a search limit.
    pub fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
        }
    }

    fn search_url(&self, q: &Query) -> Result<Url, SourceError> {
        let mut url = Url::parse(API).map_err(|e| url_error("wikidata search url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("action", "wbsearchentities");
            qp.append_pair("search", &q.search_query);
            qp.append_pair("language", "en");
            qp.append_pair("format", "json");
            qp.append_pair("limit", &self.limit.to_string());
        }
        Ok(url)
    }

    fn entity_url(&self, id: &str) -> Result<Url, SourceError> {
        let mut url = Url::parse(API).map_err(|e| url_error("wikidata entity url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("action", "wbgetentities");
            qp.append_pair("ids", id);
            qp.append_pair("languages", "en");
            qp.append_pair("format", "json");
            qp.append_pair("props", "labels|descriptions|sitelinks");
        }
        Ok(url)
    }
}

#[async_trait]
impl SourceAdapter for WikidataAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("wikidata")
    }

    fn best_for(&self) -> &'static [QuestionType] {
        &[QuestionType::Fact, QuestionType::Definition]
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
        let v: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| parse_error("wikidata search json", e))?;
        let search = v
            .get("search")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default();
        let mut docs = Vec::new();
        for item in search.into_iter().take(self.limit.max(1)) {
            let Some(id) = item.get("id").and_then(|x| x.as_str()) else {
                continue;
            };
            let label = item.get("label").and_then(|x| x.as_str()).unwrap_or(id);
            let desc = item
                .get("description")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let concepturi = item
                .get("concepturi")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            // Fetch entity details for richer text.
            let entity_url = self.entity_url(id)?;
            let entity_resp = fx
                .get(FetchRequest {
                    url: entity_url.into(),
                    accept: None,
                })
                .await
                .map_err(SourceError::from)?;
            let ev: Value = serde_json::from_slice(&entity_resp.body)
                .map_err(|e| parse_error("wikidata entity json", e))?;
            let entity = ev.get("entities").and_then(|e| e.get(id));
            let entity_desc = entity
                .and_then(|e| e.get("descriptions"))
                .and_then(|d| d.get("en"))
                .and_then(|l| l.get("value"))
                .and_then(|v| v.as_str())
                .unwrap_or(desc);
            let sitelink = entity
                .and_then(|e| e.get("sitelinks"))
                .and_then(|s| s.get("enwiki"))
                .and_then(|t| t.get("title"))
                .and_then(|v| v.as_str());
            let page_url = if let Some(title) = sitelink {
                let mut u = Url::parse("https://en.wikipedia.org/wiki/")
                    .map_err(|e| url_error("wikidata wiki url", e))?;
                u.path_segments_mut()
                    .map_err(|_| SourceError::Other("bad base".into()))?
                    .pop_if_empty()
                    .push(&title.replace(' ', "_"));
                u
            } else if !concepturi.is_empty() {
                Url::parse(concepturi).map_err(|e| url_error("wikidata concept uri", e))?
            } else {
                Url::parse(&format!("https://www.wikidata.org/wiki/{id}"))
                    .map_err(|e| url_error("wikidata id url", e))?
            };
            let text = if entity_desc.is_empty() {
                label.to_string()
            } else {
                format!("{label}: {entity_desc}")
            };
            docs.push(Document {
                title: label.to_string(),
                url: page_url.into(),
                text,
                source: self.id(),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: None,
                    accepted: false,
                    license: Some("CC0 1.0".to_string()),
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
    fn query(raw: &str) -> Query {
        Query {
            raw: raw.into(),
            keywords: vec![raw.into()],
            search_query: raw.into(),
            qtype: QuestionType::Fact,
            rewrites: vec![],
            entities: vec![],
        }
    }
    #[tokio::test]
    async fn parses_fixture() {
        let fx = FakeFetcher::from_pairs([
            (
                "wbsearchentities",
                include_str!("../../fixtures/wikidata_search.json"),
            ),
            (
                "wbgetentities",
                include_str!("../../fixtures/wikidata_entity.json"),
            ),
        ]);
        let docs = WikidataAdapter::new(1)
            .fetch(&query("Douglas Adams"), &fx)
            .await
            .unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].source.as_str(), "wikidata");
        assert!(docs[0].text.contains("Douglas Adams"));
    }
}
