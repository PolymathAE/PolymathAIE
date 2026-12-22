//! Test utilities for adapter tests.

use std::collections::VecDeque;
use std::sync::Mutex;

use ae_types::{FetchError, FetchRequest, FetchResponse, Fetcher};
use async_trait::async_trait;
use url::Url;

/// A fake fetcher that returns fixture bytes when the URL contains a key.
pub struct FakeFetcher {
    rules: Vec<(String, Vec<u8>)>,
    calls: Mutex<Vec<String>>,
}

impl FakeFetcher {
    /// Creates a fetcher from (substring, body) pairs.
    pub fn from_pairs<const N: usize>(pairs: [(&str, &str); N]) -> Self {
        Self {
            rules: pairs
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
                .collect(),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Returns recorded URLs.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl Fetcher for FakeFetcher {
    async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        let url = req.url.to_string();
        self.calls.lock().unwrap().push(url.clone());
        for (key, body) in &self.rules {
            if url.contains(key) {
                return Ok(FetchResponse {
                    url: req.url,
                    status: 200,
                    content_type: Some("application/json".to_string()),
                    body: body.clone(),
                });
            }
        }
        Err(FetchError::Message(format!("no fixture for url: {url}")))
    }
}

/// A fetcher that should never be called.
pub struct NoopFetcher;

#[async_trait]
impl Fetcher for NoopFetcher {
    async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        Err(FetchError::Message(format!(
            "unexpected fetch: {}",
            req.url
        )))
    }
}
