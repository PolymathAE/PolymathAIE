//! Stack Exchange adapter (Stack Overflow by default).

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::util::{html_to_text, parse_error, url_error};

fn attribution(title: &str, item: &Value) -> String {
    let owner = &item["owner"];
    let Some(name) = owner["display_name"].as_str() else {
        return title.to_string();
    };
    match owner["link"]
        .as_str()
        .filter(|link| link.starts_with("https://stackoverflow.com/users/"))
    {
        Some(profile) => format!("{title} — {name} ({profile})"),
        None => format!("{title} — {name}"),
    }
}

const API_BASE: &str = "https://api.stackexchange.com/2.3";

/// Stack Exchange adapter using the public API.
#[derive(Debug, Clone)]
pub struct StackExchangeAdapter {
    site: String,
}

impl StackExchangeAdapter {
    /// Creates a new adapter for the given site (e.g. `stackoverflow`).
    pub fn new(site: impl Into<String>) -> Self {
        Self { site: site.into() }
    }

    fn search_url(&self, q: &Query) -> Result<Url, SourceError> {
        let mut url = Url::parse(&format!("{API_BASE}/search/advanced"))
            .map_err(|e| url_error("stackexchange search url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("order", "desc");
            qp.append_pair("sort", "relevance");
            qp.append_pair("q", &q.search_query);
            qp.append_pair("site", &self.site);
            qp.append_pair("filter", "withbody");
        }
        Ok(url)
    }

    fn answers_url(&self, ids: &[i64]) -> Result<Url, SourceError> {
        let joined = ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(";");
        let mut url = Url::parse(&format!("{API_BASE}/questions/{joined}/answers"))
            .map_err(|e| url_error("stackexchange answers url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("site", &self.site);
            qp.append_pair("filter", "withbody");
            qp.append_pair("sort", "votes");
        }
        Ok(url)
    }
}

impl Default for StackExchangeAdapter {
    fn default() -> Self {
        Self {
            site: "stackoverflow".to_string(),
        }
    }
}

#[async_trait]
impl SourceAdapter for StackExchangeAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("stackexchange")
    }

    fn best_for(&self) -> &'static [QuestionType] {
        &[QuestionType::HowTo, QuestionType::Error, QuestionType::Fact]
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
            .map_err(|e| parse_error("stackexchange search json", e))?;
        let items = v
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();

        let mut docs = Vec::new();
        let mut ids: Vec<i64> = Vec::new();
        let mut question_titles: std::collections::HashMap<i64, (String, String)> =
            std::collections::HashMap::new();

        for item in &items {
            let qid = item.get("question_id").and_then(|x| x.as_i64());
            let title = item
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or("Stack Overflow question");
            let body = item.get("body").and_then(|x| x.as_str()).unwrap_or("");
            let link = item
                .get("link")
                .and_then(|x| x.as_str())
                .unwrap_or("https://stackoverflow.com/");
            let score = item.get("score").and_then(|x| x.as_i64());
            let accepted = false;
            let url = Url::parse(link)
                .unwrap_or_else(|_| Url::parse("https://stackoverflow.com/").unwrap());
            let text = html_to_text(body);
            if let Some(id) = qid {
                ids.push(id);
                question_titles.insert(id, (title.to_string(), link.to_string()));
            }
            if !text.is_empty() {
                docs.push(Document {
                    title: attribution(title, item),
                    url: url.into(),
                    text,
                    source: self.id(),
                    fetched_at: SystemTime::now(),
                    meta: DocMeta {
                        votes: score,
                        accepted,
                        license: item["content_license"].as_str().map(str::to_string),
                        lang: Some("en".to_string()),
                        ..Default::default()
                    },
                });
            }
        }

        if ids.is_empty()
            || v["quota_remaining"].as_u64() == Some(0)
            || v["backoff"].as_u64().is_some_and(|seconds| seconds > 0)
        {
            return Ok(docs);
        }
        // limit to first 10 ids to stay polite
        ids.truncate(10);
        let answers_url = self.answers_url(&ids)?;
        let resp = fx
            .get(FetchRequest {
                url: answers_url.into(),
                accept: None,
            })
            .await
            .map_err(SourceError::from)?;
        let v: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| parse_error("stackexchange answers json", e))?;
        let items = v
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        for item in items {
            let body = item.get("body").and_then(|x| x.as_str()).unwrap_or("");
            let score = item.get("score").and_then(|x| x.as_i64());
            let accepted = item
                .get("is_accepted")
                .and_then(|x| x.as_bool())
                .unwrap_or_default();
            let qid = item.get("question_id").and_then(|x| x.as_i64());
            let aid = item.get("answer_id").and_then(|x| x.as_i64());
            let (qtitle, qlink) = qid
                .and_then(|id| question_titles.get(&id).cloned())
                .unwrap_or_else(|| {
                    (
                        "Stack Overflow answer".to_string(),
                        "https://stackoverflow.com/".to_string(),
                    )
                });
            let link = if let Some(aid) = aid {
                format!("{qlink}#{}", aid)
            } else {
                qlink
            };
            let url = Url::parse(&link)
                .unwrap_or_else(|_| Url::parse("https://stackoverflow.com/").unwrap());
            let text = html_to_text(body);
            if text.is_empty() {
                continue;
            }
            docs.push(Document {
                title: attribution(&format!("Answer: {qtitle}"), &item),
                url: url.into(),
                text,
                source: self.id(),
                fetched_at: SystemTime::now(),
                meta: DocMeta {
                    votes: score,
                    accepted,
                    license: item["content_license"].as_str().map(str::to_string),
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
            raw: raw.to_string(),
            keywords: raw.split_whitespace().map(|s| s.to_lowercase()).collect(),
            search_query: raw.to_string(),
            qtype: QuestionType::Error,
            rewrites: vec![],
            entities: vec![],
        }
    }

    #[tokio::test]
    async fn parses_questions_and_answers() {
        let fx = FakeFetcher::from_pairs([
            (
                "search/advanced",
                include_str!("../../fixtures/stackexchange_search.json"),
            ),
            (
                "/answers",
                include_str!("../../fixtures/stackexchange_answers.json"),
            ),
        ]);
        let adapter = StackExchangeAdapter::default();
        let docs = adapter
            .fetch(&query("NullPointerException"), &fx)
            .await
            .unwrap();
        assert!(docs.len() >= 2);
        use ae_types::Splitter;
        assert_eq!(docs.iter().filter(|d| d.meta.accepted).count(), 1);
        let answer = docs.iter().find(|d| d.meta.accepted).unwrap();
        let parts = ae_passages::TextSplitter.split(answer);
        assert!(parts.iter().any(|p| p.kind == ae_types::PassageKind::Code
            && p.text.contains("s.length()")
            && p.prior > 1.25));
        assert!(docs.iter().any(|d| d.text.contains("NullPointerException")));
        assert!(docs.iter().any(|d| d.text.contains("```")));
    }

    #[test]
    fn builds_search_url() {
        let a = StackExchangeAdapter::default();
        let u = a.search_url(&query("rust borrow checker")).unwrap();
        assert!(u
            .as_str()
            .contains("api.stackexchange.com/2.3/search/advanced"));
        assert!(u.as_str().contains("site=stackoverflow"));
        assert!(u.as_str().contains("filter=withbody"));
        assert!(u.as_str().contains("q=rust+borrow+checker"));
    }
    #[tokio::test]
    async fn retains_reported_license_and_honors_backoff() {
        let fx = FakeFetcher::from_pairs([(
            "search/advanced",
            r#"{"backoff":60,"items":[{"question_id":21,"title":"Debugging","body":"Check the stack trace","owner":{"display_name":"Alex"},"content_license":"CC BY-SA 3.0"}]}"#,
        )]);
        let docs = StackExchangeAdapter::default()
            .fetch(&query("debugging"), &fx)
            .await
            .unwrap();
        assert_eq!(fx.calls().len(), 1);
        assert!(docs[0].title.contains("Alex"));
        assert_eq!(docs[0].meta.license.as_deref(), Some("CC BY-SA 3.0"));
    }
}
