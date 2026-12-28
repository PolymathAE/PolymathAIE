//! arXiv adapter using the Atom API.

use std::time::SystemTime;

use ae_types::{
    DocMeta, Document, FetchRequest, Fetcher, Query, QuestionType, SourceAdapter, SourceError,
    SourceId,
};
use async_trait::async_trait;
use url::Url;

use crate::util::url_error;

/// arXiv source adapter.
#[derive(Debug, Clone, Default)]
pub struct ArxivAdapter;

fn extract_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let after_open = &block[start..];
    let gt = after_open.find('>')?;
    let content_start = start + gt + 1;
    let end = block[content_start..].find(&close)? + content_start;
    Some(block[content_start..end].trim().to_string())
}

fn extract_link_href(block: &str) -> Option<String> {
    // look for <link ... href="..." ...>
    let mut rest = block;
    while let Some(pos) = rest.find("<link") {
        let seg = &rest[pos..];
        let end = seg.find('>')?;
        let tag = &seg[..end];
        if let Some(h) = extract_attr(tag, "href") {
            // prefer alternate/html or any
            if tag.contains("rel=\"alternate\"") || !tag.contains("rel=") {
                return Some(h);
            }
            // keep looking but remember
            return Some(h);
        }
        rest = &seg[end + 1..];
    }
    None
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

#[async_trait]
impl SourceAdapter for ArxivAdapter {
    fn id(&self) -> SourceId {
        SourceId::from("arxiv")
    }
    fn best_for(&self) -> &'static [QuestionType] {
        &[
            QuestionType::Definition,
            QuestionType::Fact,
            QuestionType::Why,
        ]
    }
    async fn fetch(&self, q: &Query, fx: &dyn Fetcher) -> Result<Vec<Document>, SourceError> {
        let mut url = Url::parse("https://export.arxiv.org/api/query")
            .map_err(|e| url_error("arxiv url", e))?;
        {
            let mut qp = url.query_pairs_mut();
            let expression = q
                .search_query
                .split_whitespace()
                .map(|word| format!("all:{word}"))
                .collect::<Vec<_>>()
                .join(" AND ");
            qp.append_pair("search_query", &expression);
            qp.append_pair("start", "0");
            qp.append_pair("max_results", "5");
        }
        let resp = fx
            .get(FetchRequest {
                url: url.into(),
                accept: None,
            })
            .await
            .map_err(SourceError::from)?;
        let body = String::from_utf8_lossy(&resp.body);
        let mut docs = Vec::new();
        for part in body.split("<entry>").skip(1) {
            let block = match part.split("</entry>").next() {
                Some(b) => b,
                None => continue,
            };
            let title = decode_xml_entities(
                &extract_tag(block, "title")
                    .unwrap_or_default()
                    .replace('\n', " "),
            )
            .trim()
            .to_string();
            let summary = decode_xml_entities(&extract_tag(block, "summary").unwrap_or_default())
                .trim()
                .to_string();
            let link = extract_tag(block, "id")
                .or_else(|| extract_link_href(block))
                .unwrap_or_else(|| "https://arxiv.org/".to_string());
            let url = Url::parse(&link.replacen("http://arxiv.org/", "https://arxiv.org/", 1))
                .unwrap_or_else(|_| Url::parse("https://arxiv.org/").unwrap());
            if title.is_empty() {
                continue;
            }
            let text = if summary.is_empty() {
                title.clone()
            } else {
                format!("{title}\n\n{summary}")
            };
            docs.push(Document {
                title,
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
            raw: "rust".into(),
            keywords: vec!["rust".into()],
            search_query: "rust".into(),
            qtype: QuestionType::Definition,
            rewrites: vec![],
            entities: vec![],
        }
    }
    #[tokio::test]
    async fn parses_atom_fixture() {
        let fx = FakeFetcher::from_pairs([(
            "export.arxiv.org/api/query",
            include_str!("../../fixtures/arxiv_search.xml"),
        )]);
        let mut query = q();
        query.search_query = "rust safety".into();
        let docs = ArxivAdapter.fetch(&query, &fx).await.unwrap();
        assert!(fx.calls()[0].contains("all%3Arust+AND+all%3Asafety"));
        assert_eq!(docs[0].url, "https://arxiv.org/abs/2101.00001v1");
        assert_eq!(docs.len(), 1);
        assert!(docs[0].text.contains("Rust & safety"));
        assert_eq!(docs[0].source.as_str(), "arxiv");
    }
}
