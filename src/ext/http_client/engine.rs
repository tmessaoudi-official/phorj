//! `Core.HttpClientModule` request engine: TLS-capable exchange, SSRF IP-blocking, redirect following.

use super::guard::{redirect_refusal, refusal, Policy};
use super::protocol::{
    classify_io, default_port, parse_url, read_response, resolve_location, RawResponse, Url,
};
use std::io::Write;
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn write_request(
    w: &mut impl Write,
    method: &str,
    url: &Url,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<(), String> {
    let mut req = format!("{method} {} HTTP/1.1\r\n", url.target);
    let has = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
    if !has("host") {
        let default = url.port == default_port(url.https);
        if default {
            req.push_str(&format!("Host: {}\r\n", url.host));
        } else {
            req.push_str(&format!("Host: {}:{}\r\n", url.host, url.port));
        }
    }
    req.push_str("Connection: close\r\nAccept-Encoding: identity\r\n");
    if (!body.is_empty() || matches!(method, "POST" | "PUT" | "PATCH")) && !has("content-length") {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (n, v) in headers {
        req.push_str(&format!("{n}: {v}\r\n"));
    }
    req.push_str("\r\n");
    w.write_all(req.as_bytes())
        .and_then(|()| w.write_all(body))
        .and_then(|()| w.flush())
        .map_err(|e| classify_io(&e))
}

/// One HTTP exchange (no redirect logic here). https rides rustls with webpki roots. `policy` says
/// which resolved addresses this connection refuses (`guard::refusal`).
fn exchange(
    url: &Url,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u64,
    policy: Policy,
) -> Result<RawResponse, String> {
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let addr = format!("{}:{}", url.host, url.port);
    // DNS-PIN + SSRF guard (DEC-270): resolve ONCE, and connect to THAT resolved IP — never re-resolve
    // (defeats DNS-rebinding, where a second lookup swaps in a private address). The chosen address is
    // checked by `guard::refusal` under the client's policy; blocking here (before connect) covers
    // every redirect hop too, since each hop re-enters `exchange` with its own freshly-resolved host.
    let sock_addrs = std::net::ToSocketAddrs::to_socket_addrs(&addr)
        .map_err(|e| {
            format!("<<ConnectionFailedError>>Core.HttpClientModule: resolve `{addr}`: {e}")
        })?
        .next()
        .ok_or_else(|| {
            format!(
                "<<ConnectionFailedError>>Core.HttpClientModule: `{addr}` resolved to no address"
            )
        })?;
    if let Some(refused) = refusal(sock_addrs.ip(), &addr, policy) {
        return Err(refused);
    }
    let stream = TcpStream::connect_timeout(&sock_addrs, timeout).map_err(|e| classify_io(&e))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| classify_io(&e))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| classify_io(&e))?;
    if url.https {
        let root_store = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let config = rustls::ClientConfig::builder_with_provider(crate::tls_provider::provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("<<TlsError>>Core.HttpClientModule: {e}"))?
            .with_root_certificates(root_store)
            .with_no_client_auth();
        let name: rustls::pki_types::ServerName<'static> =
            url.host.clone().try_into().map_err(|_| {
                format!(
                    "<<TlsError>>Core.HttpClientModule: invalid TLS name `{}`",
                    url.host
                )
            })?;
        let conn = rustls::ClientConnection::new(Arc::new(config), name)
            .map_err(|e| format!("<<TlsError>>Core.HttpClientModule: {e}"))?;
        let mut tls = rustls::StreamOwned::new(conn, stream);
        write_request(&mut tls, method, url, headers, body)?;
        read_response(&mut tls).map_err(|e| {
            // rustls surfaces handshake failures on first I/O — retag them as TLS.
            if e.contains("Connection") && e.contains("Alert") {
                e.replace("<<ConnectionFailedError>>", "<<TlsError>>")
            } else {
                e
            }
        })
    } else {
        let mut stream = stream;
        write_request(&mut stream, method, url, headers, body)?;
        read_response(&mut stream)
    }
}

/// Two http(s) URLs share an ORIGIN iff scheme, host (ASCII-case-insensitive), and port all match.
/// A redirect that crosses origins — INCLUDING an https→http downgrade (a scheme change) — must not
/// carry credentials forward (DEC-264).
pub(crate) fn same_origin(a: &Url, b: &Url) -> bool {
    a.https == b.https && a.port == b.port && a.host.eq_ignore_ascii_case(&b.host)
}

/// Headers that must be STRIPPED before following a cross-origin redirect (DEC-264): sending them to a
/// different origin leaks credentials to a host the caller never authorized (the curl CVE-2022-27774
/// class). `Cookie` and `Authorization` are the obvious ones; `Proxy-Authorization` (proxy creds) and
/// `WWW-Authenticate` (a challenge echoed back) round out the set. Same-origin hops keep every header.
fn is_credential_header(name: &str) -> bool {
    const SENSITIVE: [&str; 4] = [
        "authorization",
        "cookie",
        "proxy-authorization",
        "www-authenticate",
    ];
    SENSITIVE.iter().any(|s| name.eq_ignore_ascii_case(s))
}

/// The header set to send to `to`, given the headers sent to `from`: identical on a same-origin hop,
/// credential-stripped on a cross-origin (or downgrading) one (DEC-264). Pure + unit-tested.
pub(super) fn headers_for_hop(
    from: &Url,
    to: &Url,
    headers: &[(String, String)],
) -> Vec<(String, String)> {
    if same_origin(from, to) {
        return headers.to_vec();
    }
    headers
        .iter()
        .filter(|(n, _)| !is_credential_header(n))
        .cloned()
        .collect()
}

/// The full request: redirects (301/302/303/307/308) followed up to `max_redirects`; a 303 (and,
/// per the historical browser contract, 301/302 on POST) downgrades to GET with an empty body.
/// Credentials are stripped on any cross-origin / downgrading hop (DEC-264).
pub(crate) fn run_request(
    method: &str,
    url_str: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u64,
    max_redirects: u32,
    policy: Policy,
) -> Result<RawResponse, String> {
    let mut url = parse_url(url_str)?;
    let mut method = method.to_string();
    let mut body = body.to_vec();
    // Working header set — narrowed (never widened) as redirects cross origins. Once a credential is
    // dropped at a cross-origin hop it stays dropped, even if a later hop returns to the first origin.
    let mut headers = headers.to_vec();
    let mut hops = 0u32;
    loop {
        let resp = exchange(&url, &method, &headers, &body, timeout_ms, policy)?;
        let redirect = matches!(resp.status, 301 | 302 | 303 | 307 | 308);
        if !redirect {
            return Ok(resp);
        }
        if hops >= max_redirects {
            return Err(format!(
                "<<TooManyRedirectsError>>Core.HttpClientModule: exceeded {max_redirects} redirects"
            ));
        }
        let location = resp
            .headers
            .iter()
            .find(|(n, _)| n == "location")
            .map(|(_, v)| v.clone())
            .ok_or_else(|| {
                format!(
                    "<<ProtocolError>>Core.HttpClientModule: {} redirect without a Location header",
                    resp.status
                )
            })?;
        let next = resolve_location(&url, &location)?;
        if let Some(refused) = redirect_refusal(&next, policy) {
            return Err(refused);
        }
        headers = headers_for_hop(&url, &next, &headers);
        url = next;
        if resp.status == 303 || (matches!(resp.status, 301 | 302) && method == "POST") {
            method = "GET".into();
            body.clear();
        }
        hops += 1;
    }
}
