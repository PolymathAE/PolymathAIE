#![forbid(unsafe_code)]
//! Embedded single-page application and loopback-only answer API.
use ae_engine::Engine;
use ae_types::{Answer, Status};
use axum::{
    extract::{DefaultBodyLimit, Query, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{sse::Event, Html, Response, Sse},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::{convert::Infallible, io, sync::Arc};
use tokio::net::TcpListener;
use tokio_stream::Stream;

#[derive(Deserialize)]
struct Ask {
    question: String,
    document: Option<usize>,
}

// Keep a local corpus private even when another website is open in the browser.
async fn guard(request: Request, next: Next) -> Result<Response, StatusCode> {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !matches!(host.split(':').next(), Some("127.0.0.1" | "localhost"))
        || headers
            .get("sec-fetch-site")
            .is_some_and(|s| s != "same-origin" && s != "none")
        || headers
            .get(header::ORIGIN)
            .is_some_and(|v| v != &format!("http://{host}"))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut response = next.run(request).await;
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

async fn answer(engine: &Engine, ask: Ask) -> Result<Answer, StatusCode> {
    let question = ask.question.trim();
    if question.is_empty() || question.len() > 4096 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut result = engine.ask_in(question, ask.document).await.map_err(|e| {
        if matches!(e, ae_engine::Error::UnknownDocument) {
            return StatusCode::BAD_REQUEST;
        }
        tracing::warn!(error=%e,"answer failed");
        StatusCode::BAD_GATEWAY
    })?;
    // Never expose absolute paths. Supply the cited passage for inspection.
    for c in &mut result.answer.citations {
        if engine.source() == "local" {
            c.url.clear();
        }
        if let Some(p) = result
            .evidence
            .get(c.passage_ref.saturating_sub(1) as usize)
        {
            c.quote.clone_from(&p.passage.text);
        }
    }
    Ok(result.answer)
}

async fn stream(
    State(engine): State<Arc<Engine>>,
    Query(ask): Query<Ask>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    // Extraction selects a complete supported span before emitting any text.
    let a = answer(&engine, ask).await?;
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    tokio::spawn(async move {
        if a.status != Status::NotFound {
            for word in a.text.split_inclusive(char::is_whitespace) {
                if tx
                    .send(Ok(Event::default()
                        .event("token")
                        .data(json!(word).to_string())))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
        let _ = tx
            .send(Ok(Event::default()
                .event("final")
                .data(json!(a).to_string())))
            .await;
    });
    Ok(Sse::new(tokio_stream::wrappers::ReceiverStream::new(rx)))
}

/// Serve on an IPv4 loopback listener only.
pub async fn serve(listener: TcpListener, engine: Engine) -> io::Result<()> {
    if listener.local_addr()?.ip() != std::net::Ipv4Addr::LOCALHOST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected 127.0.0.1",
        ));
    }
    let app = Router::new()
        .route("/", get(async || Html(include_str!("../web/index.html"))))
        .route(
            "/style.css",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../web/style.css"),
                )
            }),
        )
        .route(
            "/app.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/landscape.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/landscape.js"),
                )
            }),
        )
        .route(
            "/favicon.svg",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("../web/favicon.svg"),
                )
            }),
        )
        .route("/healthz", get(async || "ok"))
        .route(
            "/v1/library",
            get(async |State(engine): State<Arc<Engine>>| {
                Json(json!({"source":engine.source(),"titles":engine.titles()}))
            }),
        )
        .route(
            "/v1/ask",
            post(
                async |State(engine): State<Arc<Engine>>, Json(ask): Json<Ask>| {
                    answer(&engine, ask).await.map(Json)
                },
            ),
        )
        .route("/v1/ask/stream", get(stream))
        .layer(DefaultBodyLimit::max(16384))
        .layer(middleware::from_fn(guard))
        .with_state(Arc::new(engine));
    axum::serve(listener, app).await
}
