//! The Rust bench server: hyper 1 (HTTP/1.1, keep-alive) on a tokio multi-thread runtime of `WORKERS` threads,
//! serde_json, rusqlite over the bundled SQLite. Routes and bodies: ../routes.md.
//!
//! usage: http-bench-rust 127.0.0.1:18086 ../data/world.db   (WORKERS sets the runtime's threads)
use std::cell::RefCell;
use std::convert::Infallible;
use std::fmt::Write as _;
use std::net::SocketAddr;

use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderValue, CONTENT_TYPE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use tokio::net::TcpListener;

const SQL: &str = "SELECT id, randomNumber FROM world WHERE id = ?";

#[derive(Serialize)]
struct Message {
    message: &'static str,
}

#[derive(Serialize)]
struct World {
    id: i64,
    #[serde(rename = "randomNumber")]
    random_number: i64,
}

thread_local! {
    // One connection per runtime thread, kept, with its statement cached by rusqlite: the routes.md policy.
    static DB: RefCell<Option<rusqlite::Connection>> = const { RefCell::new(None) };
}

fn db_path() -> String {
    std::env::args().nth(2).unwrap_or_else(|| "data/world.db".to_string())
}

/// `name`'s value as an integer, or `fallback` when it is absent, not an integer, or outside `lo..=hi`
/// (the Go server's `intParam`).
fn int_param(query: Option<&str>, name: &str, fallback: i64, lo: i64, hi: i64) -> i64 {
    let value = query
        .unwrap_or("")
        .split('&')
        .find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='));
    match value.and_then(|v| v.parse::<i64>().ok()) {
        Some(n) if (lo..=hi).contains(&n) => n,
        _ => fallback,
    }
}

fn respond(status: StatusCode, content_type: &'static str, body: impl Into<Bytes>) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(body.into()));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}

fn cpu(query: Option<&str>) -> String {
    let n = int_param(query, "n", 100, i64::MIN, i64::MAX).clamp(1, 1000);
    let mut body = String::from("<table>");
    for i in 1..=n {
        write!(body, "<tr><td>{i}</td><td>{}</td></tr>", (i * i) % 997).expect("writing to a String");
    }
    body.push_str("</table>");
    body
}

fn world(id: i64) -> rusqlite::Result<World> {
    DB.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            // rusqlite's default flags (read-write, create, URI, NO_MUTEX), as phorj's driver opens its file.
            *slot = Some(rusqlite::Connection::open(db_path())?);
        }
        let conn = slot.as_ref().expect("opened above");
        let mut statement = conn.prepare_cached(SQL)?;
        let row = statement.query_row([id], |row| Ok(World { id: row.get(0)?, random_number: row.get(1)? }));
        row
    })
}

async fn route(req: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let query = req.uri().query();
    Ok(match req.uri().path() {
        "/plaintext" => respond(StatusCode::OK, "text/plain", "Hello, World!"),
        "/json" => respond(
            StatusCode::OK,
            "application/json",
            serde_json::to_vec(&Message { message: "Hello, World!" }).expect("serializes"),
        ),
        "/cpu" => respond(StatusCode::OK, "text/html; charset=utf-8", cpu(query)),
        "/db" => match world(int_param(query, "id", 1, 1, 10_000)) {
            Ok(row) => respond(StatusCode::OK, "application/json", serde_json::to_vec(&row).expect("serializes")),
            Err(e) => respond(StatusCode::INTERNAL_SERVER_ERROR, "text/plain", e.to_string()),
        },
        _ => respond(StatusCode::NOT_FOUND, "text/plain", "Not Found"),
    })
}

fn main() {
    let addr: SocketAddr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:18086".to_string())
        .parse()
        .expect("a socket address");
    let workers = std::env::var("WORKERS").ok().and_then(|w| w.parse().ok()).unwrap_or(4);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_io()
        .build()
        .expect("a tokio runtime");
    runtime.block_on(async move {
        let listener = TcpListener::bind(addr).await.expect("bind");
        loop {
            let Ok((stream, _)) = listener.accept().await else { continue };
            let _ = stream.set_nodelay(true);
            tokio::spawn(async move {
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service_fn(route))
                    .await;
            });
        }
    });
}
