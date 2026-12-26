#![forbid(unsafe_code)]
use ae_engine::Engine;
use anyhow::{ensure, Result};
use clap::{Parser, Subcommand, ValueEnum};
use std::{path::PathBuf, time::Duration};

#[derive(Parser)]
#[command(about = "Polymath answer engine")]
struct Args {
    #[arg(long, global = true, default_value = "eval/corpus")]
    dir: PathBuf,
    #[arg(long, global = true, value_enum, default_value = "local")]
    sources: Source,
    #[arg(long, global = true)]
    json: bool,
    /// Directory of SHA-256 pinned all-MiniLM-L6-v2 files.
    #[cfg(feature = "embed")]
    #[arg(long, global = true)]
    embeddings: Option<PathBuf>,
    /// Force the extractive reader even when AE_MODEL is set.
    #[arg(long, global = true)]
    no_llm: bool,
    /// Use installed weights (tiny, smol or qwen).
    #[cfg(feature = "llm")]
    #[arg(long, global = true)]
    model: Option<String>,
    /// Try free-text generation instead of constrained source selection.
    #[cfg(feature = "llm")]
    #[arg(long, global = true, requires = "model", conflicts_with = "no_llm")]
    generate: bool,
    /// Apply local preferences when ranking results.
    #[arg(long, global = true)]
    use_feedback: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Source {
    Local,
    Wikipedia,
    Auto,
    Github,
    Docs,
    Arxiv,
    Stackexchange,
    Wikidata,
    Hackernews,
}

#[derive(Subcommand)]
enum Command {
    /// List, download or verify a license-labeled GGUF bundle.
    #[cfg(feature = "llm")]
    Models {
        #[command(subcommand)]
        action: ModelAction,
    },
    /// Store a local vote for a named source.
    Feedback {
        source: String,
        #[arg(value_enum)]
        vote: Vote,
    },
    /// Manage cached HTTP responses.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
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
    /// Run the offline or Wikipedia retrieval benchmark.
    Eval {
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Vote {
    Up,
    Down,
    Reset,
}
#[derive(Subcommand)]
enum CacheAction {
    Clear,
}
#[cfg(feature = "llm")]
#[derive(Subcommand)]
enum ModelAction {
    List,
    Download { id: String },
    Verify { id: String },
}
#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    #[cfg(feature = "llm")]
    if let Command::Models { action } = &args.command {
        use ae_engine::models;
        match action {
            ModelAction::List => {
                let entries = models::catalog()?;
                if args.json {
                    println!("{}", serde_json::to_string(&entries)?);
                } else {
                    for m in entries {
                        println!("{}  {}  Q4_K_M  {}", m.id, m.name, m.license);
                    }
                }
            }
            ModelAction::Download { id } | ModelAction::Verify { id } => {
                let m = models::lookup(id)?;
                eprintln!(
                    "{} · {} · https://www.apache.org/licenses/LICENSE-2.0",
                    m.name, m.license
                );
                if matches!(action, ModelAction::Download { .. }) {
                    m.download().await?;
                } else {
                    m.verify().await?;
                }
                println!(
                    "{}",
                    serde_json::json!({"model":id,"verified":true,"license":m.license})
                );
            }
        }
        return Ok(());
    }
    match &args.command {
        Command::Feedback { source, vote } => {
            let delta = match vote {
                Vote::Up => 1,
                Vote::Down => -1,
                Vote::Reset => 0,
            };
            let w = ae_engine::feedback::vote(source.clone(), delta).await?;
            println!(
                "{}",
                serde_json::json!({"source":source,"weight":(f64::from(w)*100.).round()/100.})
            );
            return Ok(());
        }
        Command::Cache {
            action: CacheAction::Clear,
        } => {
            ae_engine::clear_cache().await?;
            return Ok(());
        }
        _ => {}
    }
    let engine = match args.sources {
        Source::Local => Engine::local(args.dir).await?,
        s => Engine::remote(s.to_possible_value().unwrap().get_name()).expect("source"),
    };
    #[cfg(feature = "embed")]
    let engine = if let Some(dir) = args.embeddings {
        engine.with_embeddings(dir).await?
    } else {
        engine
    };
    #[cfg(feature = "llm")]
    let engine = if let Some(id) = args
        .model
        .or_else(|| std::env::var("AE_MODEL").ok())
        .filter(|_| !args.no_llm)
    {
        if args.generate {
            engine.with_generation(&id).await?
        } else {
            engine.with_model(&id).await?
        }
    } else {
        engine
    };
    let engine = if args.use_feedback {
        engine.with_feedback().await?
    } else {
        engine
    };
    match args.command {
        #[cfg(feature = "llm")]
        Command::Models { .. } => unreachable!("handled before engine setup"),
        Command::Feedback { .. } | Command::Cache { .. } => {
            unreachable!("handled before engine setup")
        }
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
            let live = !matches!(args.sources, Source::Local);
            ensure!(
                !live || matches!(args.sources, Source::Wikipedia) || file.is_some(),
                "provide --file for this source"
            );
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
                    "hit@1 {}/{} · hit@5 {}/{} · answer match {}/{} · {} ms",
                    r.hit1, r.total, r.hit5, r.total, r.matched, r.total, r.elapsed_ms
                );
            }
            if default {
                ensure!(
                    r.hit5 == r.total && (if live { r.hit1 >= 8 } else { r.hit1 == r.total }),
                    "retrieval parity failed"
                );
            }
        }
    }
    Ok(())
}
