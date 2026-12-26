#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Source adapters for the Answer Engine.
//!
//! Each adapter implements [`ae_types::SourceAdapter`], performs network I/O only
//! through [`ae_types::Fetcher`], and parses payloads with `serde_json` (or
//! minimal XML string handling for Atom feeds).
//!
//! Adapters are feature-gated. Use [`all_adapters`] to construct the enabled set
//! from a [`SourcesConfig`].

use std::path::PathBuf;
use std::sync::Arc;

use ae_types::{SourceAdapter, SourceId};

/// Configuration for constructing source adapters.
#[derive(Debug, Clone)]
pub struct SourcesConfig {
    /// Directory for the local corpus adapter.
    pub local_dir: Option<PathBuf>,
    /// Maximum Wikipedia search hits to request.
    pub wikipedia_hits: usize,
    /// Enabled source ids. Only adapters whose id is present are constructed.
    pub enabled: Vec<SourceId>,
}

impl Default for SourcesConfig {
    fn default() -> Self {
        Self {
            local_dir: None,
            wikipedia_hits: 5,
            enabled: default_enabled(),
        }
    }
}

fn default_enabled() -> Vec<SourceId> {
    vec![
        SourceId::from("wikipedia"),
        SourceId::from("local"),
        SourceId::from("stackexchange"),
        SourceId::from("wikidata"),
        SourceId::from("github"),
        SourceId::from("hackernews"),
        SourceId::from("arxiv"),
        SourceId::from("docs"),
    ]
}

fn is_enabled(config: &SourcesConfig, id: &str) -> bool {
    config.enabled.iter().any(|s| s.as_str() == id)
}

/// Constructs all enabled adapters based on `config` and compiled features.
///
/// Adapters not compiled in or not listed in [`SourcesConfig::enabled`] are omitted.
pub fn all_adapters(config: &SourcesConfig) -> Vec<Arc<dyn SourceAdapter>> {
    let mut out: Vec<Arc<dyn SourceAdapter>> = Vec::new();

    #[cfg(feature = "wikipedia")]
    if is_enabled(config, "wikipedia") {
        out.push(Arc::new(adapters::wikipedia::WikipediaAdapter::new(
            config.wikipedia_hits,
        )));
    }

    #[cfg(feature = "local")]
    if is_enabled(config, "local") {
        if let Some(dir) = &config.local_dir {
            out.push(Arc::new(adapters::local::LocalDirAdapter::new(dir.clone())));
        }
    }

    #[cfg(feature = "stackexchange")]
    if is_enabled(config, "stackexchange") {
        out.push(Arc::new(
            adapters::stackexchange::StackExchangeAdapter::default(),
        ));
    }

    #[cfg(feature = "wikidata")]
    if is_enabled(config, "wikidata") {
        out.push(Arc::new(adapters::wikidata::WikidataAdapter::default()));
    }

    #[cfg(feature = "github")]
    if is_enabled(config, "github") {
        out.push(Arc::new(adapters::github::GithubAdapter::default()));
    }

    #[cfg(feature = "hackernews")]
    if is_enabled(config, "hackernews") {
        out.push(Arc::new(adapters::hackernews::HackerNewsAdapter::default()));
    }

    #[cfg(feature = "arxiv")]
    if is_enabled(config, "arxiv") {
        out.push(Arc::new(adapters::arxiv::ArxivAdapter::default()));
    }

    #[cfg(feature = "docs")]
    if is_enabled(config, "docs") {
        out.push(Arc::new(adapters::docs::DocsAdapter::default()));
    }

    out
}

pub mod adapters;
#[cfg(test)]
mod testutil;
mod util;
