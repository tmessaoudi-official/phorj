//! `Core.HttpClientModule` (W3-2 — the TOP-20 #2 parity blocker): a SYNC HTTP/1.1 client, std
//! `TcpStream` + `rustls` for https. The `Core.Database`/`Core.Mail` architecture verbatim: natives under
//! the disjoint `Core.Native.HttpClient` qualifier return the prelude-local `HcResult<T>`; the prelude
//! throws the typed `HttpClientError` taxonomy off `<<Kind>>` markers. Native-only
//! (`E-TRANSPILE-HTTPCLIENT`, pipeline ladder gate): live network I/O cannot be byte-identical —
//! a faithful PHP curl-mapping is a recorded future lift, never a silent one. All natives are
//! `pure:false` (spine-quarantined); correctness is `tests/http_client.rs` against an in-process
//! `std::net::TcpListener` fixture server (deterministic, no external network).
//!
//! Scope (v1, honest): HTTP/1.1 over http/https · request bodies · custom headers · redirect
//! following (≤ limit, GET/HEAD semantics preserved, 303 → GET) · `Content-Length` AND chunked
//! response bodies · one timeout for the whole exchange · response size cap (64 MB) · `Accept-Encoding:
//! identity` (no compression — honest, no silent gunzip). NOT in v1 (documented): HTTP/2,
//! keep-alive pooling, proxies, cookies (userland or a later slice).

use super::engine::run_request;
use super::guard::Policy;
use super::protocol::RawResponse;
use crate::native::{NativeEval, NativeFn};
use crate::types::Ty;
use crate::value::{alloc, faults::FAULT_OUT_OF_MEMORY, DbObject, EnumVal, Value};
use std::any::Any;
use std::rc::Rc;

// ── HcResult wrappers (the DatabaseResult mechanism) ───────────────────────────────────────────────────────

fn success(v: Value) -> Value {
    Value::Enum(Rc::new(EnumVal {
        ty: "HcResult".into(),
        variant: "Ok".into(),
        payload: crate::value::Payload::One(v),
    }))
}

fn failure(msg: String) -> Value {
    Value::Enum(Rc::new(EnumVal {
        ty: "HcResult".into(),
        variant: "Err".into(),
        payload: crate::value::Payload::One(Value::Str(msg.into())),
    }))
}

/// No memory is a fault, not a failure (DEC-778).
fn wrap(inner: Result<Value, String>) -> Result<Value, String> {
    match inner {
        Ok(v) => Ok(success(v)),
        Err(msg) if msg == FAULT_OUT_OF_MEMORY => Err(msg),
        Err(msg) => Ok(failure(msg)),
    }
}

// ── Natives ──────────────────────────────────────────────────────────────────────────────────────────

/// The response handle (`Value::Db`-opaque, the Core.Database pattern): inert data the typed accessor
/// natives below read; the prelude wraps it in the `HttpResponse` class.
#[derive(Debug)]
struct HttpRespObj {
    resp: RawResponse,
}

impl DbObject for HttpRespObj {
    fn kind(&self) -> &'static str {
        "http-response"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn as_resp(v: &Value) -> Result<&HttpRespObj, String> {
    match v {
        Value::Db(h) => h
            .as_any()
            .downcast_ref::<HttpRespObj>()
            .ok_or_else(|| "Core.HttpClientModule: expected a response handle".to_string()),
        other => Err(format!(
            "Core.HttpClientModule: expected a response handle, got {}",
            other.type_name()
        )),
    }
}

fn text_len(v: &Value) -> usize {
    match v {
        Value::Str(s) => s.len(),
        _ => 0,
    }
}

/// `HttpClientSys.request(method, url, headerNames, headerValues, body, timeoutMs, maxRedirects,
/// allowPrivateHosts, allowLoopback, allowInsecureRedirects)` → an opaque response handle the typed
/// accessors below read.
fn request_inner(args: &[Value]) -> Result<Value, String> {
    let (method, url, hn, hv, body, timeout_ms, max_redirects, policy) = match args {
        [Value::Str(m), Value::Str(u), Value::List(hn), Value::List(hv), body, Value::Int(t), Value::Int(r), Value::Bool(ap), Value::Bool(al), Value::Bool(ai)] => {
            let policy = Policy {
                allow_private: *ap,
                allow_loopback: *al,
                allow_insecure_redirects: *ai,
            };
            (m.as_str(), u.as_str(), hn, hv, body, *t, *r, policy)
        }
        _ => {
            return Err(
                "Core.HttpClientModule.__request expects (string, string, List, List, bytes|string, int, int, bool, bool, bool)"
                    .into(),
            )
        }
    };
    // The address in its parts and in messages; each header as given, as sent on and after a redirect, and
    // in the head, which doubles as it grows. A message that refuses an address or a name shows each byte as
    // up to six. The body is lent.
    let given: usize = hn.iter().chain(hv.iter()).map(text_len).sum();
    let line = 3 * (std::mem::size_of::<(String, String)>() + alloc::HEADERS);
    let lines = alloc::product(hn.len(), line)?;
    let shown = url.len() + hn.iter().map(text_len).sum::<usize>();
    let texts = alloc::product(method.len() + given, 6)?.saturating_add(alloc::product(shown, 24)?);
    alloc::admit::<u8>(texts.saturating_add(lines))?;
    let method_up = method.to_ascii_uppercase();
    if !matches!(
        method_up.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
    ) {
        return Err(format!(
            "<<InvalidUrlError>>Core.HttpClientModule: unsupported method `{method}`"
        ));
    }
    if hn.len() != hv.len() {
        return Err("Core.HttpClientModule.__request: header name/value length mismatch".into());
    }
    let mut headers = Vec::with_capacity(hn.len());
    for (n, v) in hn.iter().zip(hv.iter()) {
        match (n, v) {
            (Value::Str(n), Value::Str(v)) => {
                // `engine::run_request` refuses what could forge a header line (`headers::check`).
                headers.push((n.to_string(), v.to_string()));
            }
            _ => return Err("Core.HttpClientModule.__request: headers must be strings".into()),
        }
    }
    let body: &[u8] = match body {
        Value::Bytes(b) => b,
        Value::Str(s) => s.as_bytes(),
        Value::Null => &[],
        other => {
            return Err(format!(
                "Core.HttpClientModule.__request: body must be string/bytes/null, got {}",
                other.type_name()
            ))
        }
    };
    let timeout_ms = u64::try_from(timeout_ms.max(1)).unwrap_or(30_000);
    let max_redirects = u32::try_from(max_redirects.max(0)).unwrap_or(0);
    let resp = run_request(
        &method_up,
        url,
        &headers,
        body,
        timeout_ms,
        max_redirects,
        policy,
    )?;
    Ok(Value::Db(Rc::new(HttpRespObj { resp })))
}

fn status_inner(args: &[Value]) -> Result<Value, String> {
    let r = match args {
        [h] => as_resp(h)?,
        _ => return Err("Core.HttpClientModule.__status expects (handle)".into()),
    };
    Ok(Value::Int(i64::from(r.resp.status)))
}

fn header_inner(args: &[Value]) -> Result<Value, String> {
    let (r, name) = match args {
        [h, Value::Str(n)] => {
            alloc::admit::<u8>(n.len())?;
            (as_resp(h)?, n.as_str().to_ascii_lowercase())
        }
        _ => return Err("Core.HttpClientModule.__header expects (handle, string)".into()),
    };
    let mut headers = r.resp.headers.iter();
    match headers.find(|(n, _)| *n == name) {
        Some((_, v)) => alloc::text(v),
        None => Ok(Value::Null),
    }
}

fn header_names_inner(args: &[Value]) -> Result<Value, String> {
    let r = match args {
        [h] => as_resp(h)?,
        _ => return Err("Core.HttpClientModule.__headerNames expects (handle)".into()),
    };
    let headers = &r.resp.headers;
    let len = headers.iter().map(|(n, _)| n.len()).sum();
    let names = headers.iter().map(|(n, _)| n.as_str());
    let names = alloc::texts_of(headers.len(), len, names)?;
    Ok(Value::List(Rc::new(names)))
}

fn body_bytes_inner(args: &[Value]) -> Result<Value, String> {
    let r = match args {
        [h] => as_resp(h)?,
        _ => return Err("Core.HttpClientModule.__bodyBytes expects (handle)".into()),
    };
    alloc::admit::<u8>(r.resp.body.len())?;
    Ok(Value::Bytes(Rc::new(r.resp.body.clone())))
}

fn body_text_inner(args: &[Value]) -> Result<Value, String> {
    let r = match args {
        [h] => as_resp(h)?,
        _ => return Err("Core.HttpClientModule.__bodyText expects (handle)".into()),
    };
    match std::str::from_utf8(&r.resp.body) {
        Ok(s) => alloc::text(s),
        Err(_) => Err(
            "<<ProtocolError>>Core.HttpClientModule: response body is not UTF-8 — read bodyBytes()"
                .into(),
        ),
    }
}

macro_rules! hc_native {
    ($name:ident, $inner:ident) => {
        pub(super) fn $name(args: &[Value], _out: &mut String) -> Result<Value, String> {
            wrap($inner(args))
        }
    };
}
hc_native!(hc_request, request_inner);
hc_native!(hc_status, status_inner);
hc_native!(hc_header, header_inner);
hc_native!(hc_header_names, header_names_inner);
hc_native!(hc_body_bytes, body_bytes_inner);
hc_native!(hc_body_text, body_text_inner);

pub fn http_client_natives() -> Vec<NativeFn> {
    let handle = || Ty::Named("HttpClientHandle".into(), vec![]);
    let res = |t: Ty| Ty::Named("HcResult".into(), vec![t]);
    let entry =
        |name: &'static str,
         params: Vec<Ty>,
         ret: Ty,
         eval: fn(&[Value], &mut String) -> Result<Value, String>| NativeFn {
            module: "Core.Native.HttpClient",
            name,
            params,
            ret,
            pure: false,
            eval: NativeEval::Pure(eval),
            lift_from: &[],
            php: |a| a.first().cloned().unwrap_or_else(|| "''".to_string()),
        };
    vec![
        entry(
            "request",
            vec![
                Ty::String,
                Ty::String,
                Ty::List(Box::new(Ty::String)),
                Ty::List(Box::new(Ty::String)),
                Ty::Bytes,
                Ty::Int,
                Ty::Int,
                Ty::Bool, // DEC-270: allowPrivateHosts — bypass the SSRF guard when true
                Ty::Bool, // DEC-745 (2a): allowLoopback — false refuses this machine
                Ty::Bool, // DEC-745 (3a): allowInsecureRedirects — false refuses a non-https redirect
            ],
            res(handle()),
            hc_request,
        ),
        entry("status", vec![handle()], res(Ty::Int), hc_status),
        entry(
            "header",
            vec![handle(), Ty::String],
            res(Ty::Optional(Box::new(Ty::String))),
            hc_header,
        ),
        entry(
            "headerNames",
            vec![handle()],
            res(Ty::List(Box::new(Ty::String))),
            hc_header_names,
        ),
        entry("bodyBytes", vec![handle()], res(Ty::Bytes), hc_body_bytes),
        entry("bodyText", vec![handle()], res(Ty::String), hc_body_text),
    ]
}

// Unit tests live in the sibling `http_client_tests.rs` (Invariant 13 sizing discipline), mounted
// as a child module for private visibility.
