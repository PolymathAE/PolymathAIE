#![forbid(unsafe_code)]
use ae_engine::Engine;
use agent_core::{Capability, Cost};
use agent_runtime::Pool;
use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;
#[derive(Parser)]
#[command(
    about = "Answer one Java question with cited evidence. Questions and results are logged locally."
)]
struct Args {
    question: String,
    /// Local text library.
    #[arg(long, default_value = "eval/agents/java-qa/corpus")]
    dir: PathBuf,
    /// Explicitly allow network access to an engine adapter.
    #[arg(long,value_parser=["auto","docs","github","stackexchange"],conflicts_with="dir")]
    online: Option<String>,
    /// Private directory for audit.jsonl (defaults to the user data directory).
    #[arg(long)]
    audit_dir: Option<PathBuf>,
    /// Include the full structured trace, cost and confidence.
    #[arg(long)]
    json: bool,
}
#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let log = args
        .audit_dir
        .or_else(|| {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
                .map(|dir| dir.join("polymath/java-qa"))
        })
        .context("set --audit-dir")?;
    let (engine, grant) = match args.online {
        Some(name) => (
            Engine::remote(&name).context("unknown adapter")?,
            Capability::NetRead,
        ),
        None => (Engine::local(args.dir).await?, Capability::CorpusRead),
    };
    let pool = Pool::new(
        engine,
        1,
        Cost {
            requests: 24,
            tokens: 0,
            ms: 13000,
        },
        log,
    );
    let outcome = java_qa::ask(&pool, grant, &args.question).await?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else if let Some(Some(answer)) = outcome.answers.first() {
        println!("{}", answer.text);
        for cite in &answer.citations {
            println!("[{}] {} {}", cite.passage_ref, cite.title, cite.url);
        }
    } else {
        println!("NOT_FOUND");
    }
    if outcome.partial {
        anyhow::bail!("incomplete plan, see audit log");
    }
    Ok(())
}
