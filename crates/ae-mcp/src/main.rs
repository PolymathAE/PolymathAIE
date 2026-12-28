#![forbid(unsafe_code)]
use ae_engine::Engine;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut source = "local".to_owned();
    let mut dir = "eval/corpus".to_owned();
    let mut fetch = false;
    while let Some(key) = args.next() {
        match key.as_str() {
            "--dir" => dir = args.next().ok_or_else(|| anyhow::anyhow!("missing path"))?,
            "--sources" => {
                source = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing source"))?
            }
            "--allow-scrape" => fetch = true,
            _ => anyhow::bail!("usage: ae-mcp [--dir DIR] [--sources SOURCE] [--allow-scrape]"),
        }
    }
    let engine = if source == "local" {
        Engine::local(dir.into()).await?
    } else {
        Engine::remote(&source).ok_or_else(|| anyhow::anyhow!("unknown source"))?
    };
    let mut session = ae_mcp::Session::new(engine, fetch);
    let mut input = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    loop {
        let mut buf = Vec::new();
        let count = (&mut input).take(65537).read_until(b'\n', &mut buf).await?;
        if count == 0 {
            break;
        }
        anyhow::ensure!(count <= 65536, "request too large");
        let reply = match serde_json::from_slice(&buf) {
            Ok(req) => session.respond(req).await,
            Err(_) => Some(
                serde_json::json!({"id":null,"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(data) = reply {
            output.write_all(format!("{data}\n").as_bytes()).await?;
            output.flush().await?;
        }
    }
    Ok(())
}
