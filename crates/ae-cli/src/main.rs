#![forbid(unsafe_code)]
use ae_engine::Engine;
use anyhow::{ensure, Result};
use clap::{Parser, Subcommand};
use std::{path::PathBuf, time::Duration};

#[derive(Parser)]
#[command(about = "Polymath answer engine")]
struct Args {
    #[arg(long, global = true, default_value = "eval/corpus")]
    dir: PathBuf,
    #[arg(long, global = true, default_value = "local")]
    sources: String,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the embedded browser interface on loopback.
    Serve {
        #[arg(long, default_value_t = 8787)]
        port: u16,
    },
    /// Answer one question with evidence.
    Ask {
        question: String,
        #[arg(long)]
        show_passages: bool,
    },
    /// Run the offline or live retrieval benchmark.
    Eval {
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Serve MCP JSON-RPC on stdin/stdout.
    Mcp,
    /// Clear the fetch cache when `XDG_CACHE_HOME` is set.
    CacheClear,
}

fn parse_sources(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

async fn build_engine(sources: &str, dir: PathBuf) -> Result<Engine> {
    let ids = parse_sources(sources);
    ensure!(!ids.is_empty(), "no sources selected");
    if ids.as_slice() == ["local"] {
        return Ok(Engine::local(dir).await?);
    }
    if ids.as_slice() == ["wikipedia"] {
        return Ok(Engine::wikipedia());
    }
    let local_dir = if ids.iter().any(|s| s == "local") {
        Some(dir)
    } else {
        None
    };
    Ok(Engine::remote(ids, local_dir))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if matches!(args.command, Command::CacheClear) {
        let cfg = ae_fetch::FetchConfig::default();
        ae_fetch::clear_cache(&cfg).await?;
        return Ok(());
    }
    let engine = build_engine(&args.sources, args.dir).await?;
    match args.command {
        Command::Serve { port } => {
            let listener =
                tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            eprintln!("Polymath is listening on http://{}", listener.local_addr()?);
            ae_server::serve(listener, engine).await?;
        }
        Command::Ask {
            question,
            show_passages,
        } => {
            ensure!(!question.trim().is_empty(), "empty question");
            let result = engine.ask(&question).await?;
            if args.json {
                println!("{}", serde_json::to_string(&result.answer)?);
            } else {
                println!("{}", result.answer.text);
                for c in &result.answer.citations {
                    println!("[{}] {} — {}", c.passage_ref, c.title, c.url);
                }
            }
            if show_passages {
                for p in result.evidence {
                    eprintln!(
                        "{:.2} {} — {}",
                        p.score, p.passage.doc_title, p.passage.text
                    );
                }
            }
        }
        Command::Eval { file } => {
            let live = parse_sources(&args.sources).iter().any(|s| s != "local");
            let default = file.is_none();
            let path = file.unwrap_or_else(|| {
                if live {
                    "eval/questions-wikipedia.tsv"
                } else {
                    "eval/questions-offline.tsv"
                }
                .into()
            });
            let delay = if live {
                ensure!(
                    std::env::var("AE_USER_AGENT").is_ok_and(|s| !s.trim().is_empty()),
                    "set AE_USER_AGENT for live evaluation"
                );
                Duration::from_millis(
                    std::env::var("EVAL_DELAY_MS")
                        .unwrap_or_else(|_| "1000".into())
                        .parse()?,
                )
            } else {
                Duration::ZERO
            };
            let data = tokio::fs::read_to_string(path).await?;
            let r = ae_eval::evaluate(&engine, &data, delay).await?;
            if args.json {
                println!("{}", serde_json::to_string(&r)?);
            } else {
                println!(
                    "hit@1 {}/{} · hit@5 {}/{} · answer match {}/{} · not-found {}/{} · {} ms",
                    r.hit1,
                    r.answerable,
                    r.hit5,
                    r.answerable,
                    r.matched,
                    r.answerable,
                    r.not_found_ok,
                    r.unanswerable,
                    r.elapsed_ms
                );
            }
            if default {
                if live {
                    ensure!(
                        r.hit5 == r.answerable && r.hit1 >= 8,
                        "retrieval parity failed"
                    );
                } else {
                    ensure!(
                        r.hit5 == r.answerable
                            && r.hit1 == r.answerable
                            && r.matched == r.answerable
                            && r.not_found_ok == r.unanswerable,
                        "retrieval parity failed"
                    );
                }
            }
        }
        Command::Mcp => {
            ae_mcp::serve_stdio(engine).await?;
        }
        Command::CacheClear => {}
    }
    Ok(())
}
