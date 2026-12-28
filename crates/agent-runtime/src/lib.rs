#![forbid(unsafe_code)]
//! In-process scheduler. Use one pool per application to share the engine.
use agent_core::{Agent, AgentSpec, Ask, Cost, Outcome, Planner, Runtime, Task};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{
    io::AsyncWriteExt,
    sync::{Mutex, Semaphore},
};

/// A session budget shared across all submitted plans.
pub struct Pool {
    ask: Ask,
    slots: Semaphore,
    remaining: Mutex<Cost>,
    started: Instant,
    log: Mutex<PathBuf>,
}
impl Pool {
    /// The caller supplies a private application data directory for audit logs.
    pub fn new(engine: ae_engine::Engine, parallel: usize, limit: Cost, data_dir: PathBuf) -> Self {
        Self {
            ask: Ask(engine),
            slots: Semaphore::new(parallel.clamp(1, 64)),
            remaining: Mutex::new(limit),
            started: Instant::now(),
            log: Mutex::new(data_dir.join("audit.jsonl")),
        }
    }
    /// Run a bounded read-only plan. Reserve before dispatch so parallel jobs
    /// cannot overspend. Cancellation conservatively consumes the reservation.
    pub async fn run(&self, spec: AgentSpec, task: Task) -> std::io::Result<Outcome> {
        self.run_with(spec, task, Planner).await
    }
    /// Construct a trusted domain planner with the reserved budget. Like the
    /// built-in planner, it must enforce the supplied limits on each tool call.
    pub async fn run_with<A: Agent>(
        &self,
        mut spec: AgentSpec,
        task: Task,
        build: impl FnOnce(AgentSpec) -> A,
    ) -> std::io::Result<Outcome> {
        let name = spec.name;
        let start = Instant::now();
        let max_ms = spec.budget.ms.min(
            self.remaining
                .lock()
                .await
                .ms
                .saturating_sub(ae_types::duration_ms(self.started.elapsed())),
        );
        let slot = tokio::time::timeout(Duration::from_millis(max_ms), self.slots.acquire()).await;
        let outcome = if let Ok(Ok(_guard)) = slot {
            let mut left = self.remaining.lock().await;
            let reserved = Cost {
                requests: left.requests.min(spec.budget.requests),
                tokens: left.tokens.min(spec.budget.tokens),
                ms: max_ms.saturating_sub(ae_types::duration_ms(start.elapsed())),
            };
            left.requests -= reserved.requests;
            left.tokens -= reserved.tokens;
            drop(left);
            spec.budget = reserved;
            let planner = build(spec);
            let out = planner.run(task, &Runtime { tool: &self.ask }).await;
            let mut left = self.remaining.lock().await;
            left.requests += reserved.requests.saturating_sub(out.cost.requests);
            left.tokens += reserved.tokens.saturating_sub(out.cost.tokens);
            out
        } else {
            Outcome {
                partial: true,
                trace: vec![serde_json::json!({"stop":"queue timeout"})],
                ..Default::default()
            }
        };
        self.record(name, &outcome).await?;
        Ok(outcome)
    }
    async fn record(&self, agent: &str, outcome: &Outcome) -> std::io::Result<()> {
        let path = self.log.lock().await;
        let Some(dir) = path.parent() else {
            return Err(std::io::ErrorKind::InvalidInput.into());
        };
        tokio::fs::create_dir_all(dir).await?;
        let mut line = serde_json::to_vec(
            &serde_json::json!({"timestamp":std::time::SystemTime::now(),"agent":agent,"outcome":outcome}),
        )?;
        line.push(b'\n');
        if tokio::fs::metadata(&*path)
            .await
            .is_ok_and(|m| m.len() + line.len() as u64 > 4 * 1024 * 1024)
        {
            tokio::fs::rename(&*path, path.with_extension("jsonl.1")).await?;
        }
        let mut options = tokio::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&*path).await?;
        file.write_all(&line).await?;
        file.flush().await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use agent_core::Capability;
    #[tokio::test]
    async fn parallel_jobs_share_capacity_and_rotate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        std::fs::write(&path, vec![b' '; 4 * 1024 * 1024]).unwrap();
        let engine = ae_engine::Engine::local(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/corpus"),
        )
        .await
        .unwrap();
        let limit = Cost {
            requests: 1,
            tokens: 0,
            ms: 5000,
        };
        let pool = Pool::new(engine, 2, limit, dir.path().to_owned());
        let submit = |name| {
            pool.run(
                AgentSpec {
                    name,
                    goal: "test",
                    tool: "ask",
                    grant: Capability::CorpusRead,
                    max_steps: 1,
                    budget: limit,
                },
                Task("Maven".into()),
            )
        };
        let (a, b) = tokio::join!(submit("one"), submit("two"));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_ne!(a.partial, b.partial);
        assert_eq!(a.cost.requests + b.cost.requests, 1);
        assert!(path.with_extension("jsonl.1").exists());
        let log = std::fs::read_to_string(path).unwrap();
        assert_eq!(log.lines().count(), 2);
        for row in log.lines() {
            assert!(
                serde_json::from_str::<serde_json::Value>(row).unwrap()["outcome"]["trace"]
                    .is_array()
            );
        }
    }
}
