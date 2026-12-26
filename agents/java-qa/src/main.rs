#![forbid(unsafe_code)]
//! First narrow agent: Java and library questions with citations.

use ae_engine::Engine;
use agent_core::{answer_or_unknown, AskTool};
use anyhow::{ensure, Result};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Java QA agent over the local Polymath library")]
struct Args {
    /// Question to answer.
    question: String,
    /// Local corpus directory.
    #[arg(long, default_value = "eval/corpus")]
    dir: PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    ensure!(!args.question.trim().is_empty(), "empty question");
    let engine = Engine::local(args.dir).await?;
    let tool = AskTool::new(engine);
    let outcome = answer_or_unknown(&tool, &args.question).await;
    println!("{}", outcome.text);
    if outcome.unknown {
        std::process::exit(2);
    }
    Ok(())
}
