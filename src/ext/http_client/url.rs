//! The URLs the client asks for: an absolute http(s) URL, and a redirect's `Location` against the URL in
//! use (RFC 3986). std-only, the subset a client needs.

/// A parsed absolute http(s) URL: scheme, host, port, path+query (the request target).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Url {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub target: String,
}

/// Parse an absolute `http://`/`https://` URL. Rejects other schemes, userinfo (credential
/// smuggling — pass credentials via headers, never the URL), and a host that is neither a name nor an
/// address: what this function takes for the host must be what every other reader of the URL takes for
/// it. Each is a clean `<<InvalidUrlError>>`. A fragment stays here: it is not part of a request.
pub(crate) fn parse_url(url: &str) -> Result<Url, String> {
    // `escape_debug`: a refused URL may hold the very control characters it was refused for.
    let bad = |m: &str| {
        format!(
            "<<InvalidUrlError>>Core.HttpClientModule: {m}: `{}`",
            url.escape_debug()
        )
    };
    if splits_a_line(url) {
        return Err(bad(
            "a URL may not contain a control character, a space or DEL",
        ));
    }
    let (https, rest) = if let Some(r) = after_scheme(url, "https://") {
        (true, r)
    } else if let Some(r) = after_scheme(url, "http://") {
        (false, r)
    } else {
        return Err(bad("only http:// and https:// URLs are supported"));
    };
    let (authority, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    if authority.contains('@') {
        return Err(bad(
            "URL userinfo (user:pass@) is not accepted — send credentials in a header",
        ));
    }
    let (host, port) = if let Some(h) = authority.strip_prefix('[') {
        // IPv6 literal: [::1]:8080
        let (host, after) = h
            .split_once(']')
            .ok_or_else(|| bad("unclosed IPv6 literal"))?;
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(bad("invalid IPv6 literal"));
        }
        match after.strip_prefix(':') {
            Some(p) => (host, Some(p)),
            None if after.is_empty() => (host, None),
            None => return Err(bad("junk after IPv6 literal")),
        }
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if host.is_empty() {
            return Err(bad("empty host"));
        }
        if !host.bytes().all(in_a_host_name) {
            return Err(bad(
                "a host name holds letters, digits, `.`, `-` and `_` only (another alphabet is written \
                 in its `xn--` form)",
            ));
        }
        (host, port)
    };
    let port = match port {
        // `parse` alone takes a sign.
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => {
            p.parse::<u16>().map_err(|_| bad("invalid port"))?
        }
        Some(_) => return Err(bad("invalid port")),
        None => default_port(https),
    };
    let target = without_fragment(rest);
    Ok(Url {
        https,
        host: host.to_string(),
        port,
        target: if target.starts_with('/') {
            target.to_string()
        } else {
            format!("/{target}")
        },
    })
}

/// What follows `scheme`, whose letters may be of either case.
fn after_scheme<'u>(url: &'u str, scheme: &str) -> Option<&'u str> {
    let start = url.get(..scheme.len())?;
    start
        .eq_ignore_ascii_case(scheme)
        .then(|| &url[scheme.len()..])
}

fn in_a_host_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
}

fn without_fragment(s: &str) -> &str {
    s.split('#').next().unwrap_or(s)
}

/// Whether `s` holds a byte that would end or split a request line or header written from it: an
/// ASCII control character, a space or DEL. A URL carries none of these unencoded (RFC 3986).
fn splits_a_line(s: &str) -> bool {
    s.bytes().any(|b| b <= b' ' || b == 0x7f)
}

pub(super) fn default_port(https: bool) -> u16 {
    if https {
        443
    } else {
        80
    }
}

/// Whether `s` starts with a scheme, which makes it an absolute URL: a letter, then letters, digits,
/// `+`, `-` and `.`, then a `:`.
fn has_scheme(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else {
        return false;
    };
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// Resolve a redirect `Location` against the current URL (RFC 3986, 5.2): an absolute URL stands alone,
/// `//host/path` keeps the scheme, `/path` the origin, `?query` the path too; a relative path starts at
/// the directory of the current one.
pub(crate) fn resolve_location(cur: &Url, location: &str) -> Result<Url, String> {
    if has_scheme(location) {
        return parse_url(location);
    }
    if splits_a_line(location) {
        return Err(format!(
            "<<InvalidUrlError>>Core.HttpClientModule: a redirect location may not contain a control \
             character, a space or DEL: `{}`",
            location.escape_debug()
        ));
    }
    if location.starts_with("//") {
        let scheme = if cur.https { "https" } else { "http" };
        return parse_url(&format!("{scheme}:{location}"));
    }
    let cut = |s: &str| {
        let i = s.find('?').unwrap_or(s.len());
        (s[..i].to_string(), s[i..].to_string())
    };
    let (cur_path, cur_query) = cut(&cur.target);
    let (path, query) = cut(without_fragment(location));
    let target = if path.is_empty() {
        let query = if query.is_empty() { cur_query } else { query };
        cur_path + &query
    } else if path.starts_with('/') {
        without_dots(&path) + &query
    } else {
        let directory = cur_path.rfind('/').map_or("/", |i| &cur_path[..=i]);
        without_dots(&format!("{directory}{path}")) + &query
    };
    Ok(Url {
        target,
        ..cur.clone()
    })
}

/// The absolute `path` with its `.` and `..` segments worked out; none climbs above the root.
fn without_dots(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut segments = path.split('/').skip(1).peekable();
    while let Some(segment) = segments.next() {
        let last = segments.peek().is_none();
        match segment {
            "." | ".." => {
                if segment == ".." {
                    out.pop();
                }
                if last {
                    out.push("");
                }
            }
            _ => out.push(segment),
        }
    }
    format!("/{}", out.join("/"))
}
