//! Opt-in source feedback. No queries, URLs, user identifiers or answers are stored.
use redb::{Database, ReadableTable, TableDefinition};
use std::{collections::BTreeMap, io, path::PathBuf};

const VOTES: TableDefinition<&str, i32> = TableDefinition::new("source_votes");
type Weights = BTreeMap<String, f32>;

fn file() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no user data directory"))?;
    Ok(base.join("polymath/feedback.redb"))
}
fn update(path: PathBuf, source: &str, delta: i32) -> io::Result<f32> {
    if source == "auto" || (source != "local" && super::Engine::remote(source).is_none()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a single source",
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let db = Database::create(path).map_err(io::Error::other)?;
    let tx = db.begin_write().map_err(io::Error::other)?;
    let count = {
        let mut table = tx.open_table(VOTES).map_err(io::Error::other)?;
        let current = table
            .get(source)
            .map_err(io::Error::other)?
            .map_or(0, |v| v.value());
        let next = if delta == 0 {
            0
        } else {
            current.saturating_add(delta.signum()).clamp(-10, 10)
        };
        table.insert(source, next).map_err(io::Error::other)?;
        next
    };
    tx.commit().map_err(io::Error::other)?;
    Ok(weight(count))
}
fn weight(count: i32) -> f32 {
    1. + count.clamp(-10, 10) as f32 * 0.02
}
fn read(path: PathBuf) -> io::Result<Weights> {
    let mut weights = Weights::new();
    if !path.try_exists()? {
        return Ok(weights);
    }
    let db = Database::open(path).map_err(io::Error::other)?;
    let tx = db.begin_read().map_err(io::Error::other)?;
    let table = tx.open_table(VOTES).map_err(io::Error::other)?;
    for row in table.iter().map_err(io::Error::other)? {
        let (k, v) = row.map_err(io::Error::other)?;
        weights.insert(k.value().to_string(), weight(v.value()));
    }
    Ok(weights)
}
/// Record a positive or negative vote for a named source. Zero resets its weight.
pub async fn vote(source: String, delta: i32) -> io::Result<f32> {
    tokio::task::spawn_blocking(move || update(file()?, &source, delta)).await?
}
impl super::Engine {
    /// Load a snapshot of locally stored weights for this engine.
    pub async fn with_feedback(mut self) -> io::Result<Self> {
        self.weights = tokio::task::spawn_blocking(|| read(file()?)).await??;
        Ok(self)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weights_are_local_bounded_and_resettable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("votes");
        assert_eq!(weight(100), 1.2);
        assert_eq!(weight(-100), 0.8);
        assert!(read(path.clone()).unwrap().is_empty());
        assert!(update(path.clone(), "unknown", 1).is_err());
        update(path.clone(), "github", 1).unwrap();
        assert_eq!(read(path.clone()).unwrap()["github"], 1.02);
        assert_eq!(update(path, "github", 0).unwrap(), 1.);
    }
}
