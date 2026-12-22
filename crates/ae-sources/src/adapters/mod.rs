//! Source adapter implementations.

#[cfg(feature = "wikipedia")]
pub mod wikipedia;
#[cfg(feature = "local")]
pub mod local;
#[cfg(feature = "stackexchange")]
pub mod stackexchange;
#[cfg(feature = "wikidata")]
pub mod wikidata;
#[cfg(feature = "github")]
pub mod github;
#[cfg(feature = "hackernews")]
pub mod hackernews;
#[cfg(feature = "arxiv")]
pub mod arxiv;
#[cfg(feature = "docs")]
pub mod docs;
