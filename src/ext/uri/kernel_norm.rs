//! Normalization, recomposition, and RFC 3986 §5.2 reference resolution for `Core.UriModule` —
//! the second half of the URI kernel (parse + per-component validation live in `kernel.rs`, which
//! re-exports the functions below so `kernel::…` call-sites keep their paths). Pure, deterministic.

use super::kernel::{is_unreserved, parse_ipv6, Parts};

// ── normalization (RFC 3986 §6.2.2, twin-faithful) ──────────────────────────────────────────────

/// Percent-normalize: decode ASCII-unreserved escapes, uppercase the hex of what stays encoded.
pub(super) fn pct_normalize(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16).unwrap_or(16);
            let lo = (b[i + 2] as char).to_digit(16).unwrap_or(16);
            if hi < 16 && lo < 16 {
                let v = (hi * 16 + lo) as u8;
                if is_unreserved(v) {
                    out.push(v as char);
                } else {
                    out.push('%');
                    out.push((b[i + 1] as char).to_ascii_uppercase());
                    out.push((b[i + 2] as char).to_ascii_uppercase());
                }
                i += 3;
                continue;
            }
            out.push('%');
            i += 1;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

/// Lowercase the PLAIN letters of `s`, leaving `%XX` escape hex untouched (it was already
/// uppercased by `pct_normalize`). For scheme/host normalization.
fn lowercase_plain(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push('%');
            out.push(b[i + 1] as char);
            out.push(b[i + 2] as char);
            i += 3;
        } else {
            out.push((b[i] as char).to_ascii_lowercase());
            i += 1;
        }
    }
    out
}

/// Normalized host for the GETTER surface: reg-name pct-normalized + lowercased; an IPv6 literal
/// lowercased AS WRITTEN (the twin does not re-compress); IPvFuture lowercased.
pub(super) fn norm_host_getter(h: &str) -> String {
    if h.starts_with('[') {
        return h.to_ascii_lowercase();
    }
    lowercase_plain(&pct_normalize(h))
}

/// An IPv6 literal as eight 4-digit hextets (an IPv4 tail becomes hex); `None` for any other host.
fn expand_ipv6(h: &str) -> Option<String> {
    let groups = parse_ipv6(h.strip_prefix('[')?.strip_suffix(']')?)?;
    let segs: Vec<String> = groups.iter().map(|g| format!("{g:04x}")).collect();
    Some(format!("[{}]", segs.join(":")))
}

/// Normalized host for RECOMPOSITION (`toString`): like the getter, except an IPv6 literal is
/// EXPANDED to eight 4-digit hextets (twin quirk — an IPv4-mixed tail becomes pure hex).
fn norm_host_tostring(h: &str) -> String {
    expand_ipv6(h).unwrap_or_else(|| norm_host_getter(h))
}

/// Normalized port: leading zeros stripped (`0080`→`80`), a lone `0` and the empty port kept.
pub(super) fn norm_port(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    let t = p.trim_start_matches('0');
    if t.is_empty() {
        "0".to_string()
    } else {
        t.to_string()
    }
}

/// Remove dot segments as uriparser (the twin's parser) does:
/// - a `.` goes; a trailing one, or a trailing matched `..`, leaves the `/` in front of it (`a/.` → `a/`);
/// - a matched `..` pops the previous segment (empty segments pop too: `a//b/../c` → `a//c`);
/// - an unmatched `..` is kept in a `relative` path (`../g/./h` → `../g/h`), else dropped;
/// - a leading `.` is kept when the path would read as something else without it: before an empty
///   segment with no host (`/.//a`), or before a segment with a `:` in a `relative` path (`./a:b`).
fn remove_dot_segments(path: &str, relative: bool, has_host: bool) -> String {
    let (root, body) = match path.strip_prefix('/') {
        Some(body) => ("/", body),
        None => ("", path),
    };
    format!(
        "{root}{}",
        fold_segments(body, relative, has_host).join("/")
    )
}

/// The segments [`remove_dot_segments`] leaves of a path without its root.
fn fold_segments(body: &str, relative: bool, has_host: bool) -> Vec<&str> {
    let segs: Vec<&str> = body.split('/').collect();
    let mut out: Vec<&str> = Vec::new();
    for (i, seg) in segs.iter().enumerate() {
        let next = segs.get(i + 1);
        match *seg {
            "." => {
                let needed = out.is_empty()
                    && next.is_some_and(|n| {
                        (n.is_empty() && !has_host) || (relative && n.contains(':'))
                    });
                if needed {
                    out.push(".");
                } else if next.is_none() && (has_host || !out.is_empty()) {
                    out.push(""); // the slash `.` leaves behind
                }
            }
            ".." => {
                if relative && out.last().is_none_or(|prev| *prev == "..") {
                    out.push("..");
                } else if out.pop().is_some() && next.is_none() {
                    out.push(""); // the slash a matched trailing `..` leaves behind
                }
            }
            s => out.push(s),
        }
    }
    out
}

/// Whether the twin normalizes this path as a relative one: no scheme, and no root of its own. The `/`
/// after a host is the authority's end there, so `//h/../a` keeps its `..`.
fn is_relative(p: &Parts) -> bool {
    p.scheme.is_none() && (p.host.is_some() || !p.path.starts_with('/'))
}

/// The fully-normalized components (the getter surface + `toString` recomposition input).
pub(super) fn normalize(p: &Parts) -> Parts {
    Parts {
        scheme: p.scheme.as_deref().map(str::to_ascii_lowercase),
        userinfo: p.userinfo.as_deref().map(pct_normalize),
        host: p.host.as_deref().map(norm_host_getter),
        port: p.port.as_deref().map(norm_port),
        path: remove_dot_segments(&pct_normalize(&p.path), is_relative(p), p.host.is_some()),
        query: p.query.as_deref().map(pct_normalize),
        fragment: p.fragment.as_deref().map(pct_normalize),
    }
}

// ── recomposition (RFC 3986 §5.3) ───────────────────────────────────────────────────────────────

/// The path as it must be written after the other components. Without an authority a path that starts
/// with `//` would be read as one, and without a scheme a `:` in the first segment would end one: a dot
/// segment in front (RFC 3986 §4.2, §5.3) keeps the path a path. Every string form goes through here.
fn path_text(p: &Parts) -> std::borrow::Cow<'_, str> {
    if p.host.is_none() {
        if p.path.starts_with("//") {
            return format!("/.{}", p.path).into();
        }
        let first = p.path.split('/').next().unwrap_or_default();
        if p.scheme.is_none() && first.contains(':') {
            return format!("./{}", p.path).into();
        }
    }
    p.path.as_str().into()
}

/// The raw form a wither or a resolution returns: the parts as written, except that the twin writes an
/// IPv6 literal expanded.
pub(super) fn recompose_raw(p: &Parts) -> String {
    let mut p = p.clone();
    p.host = p.host.map(|h| expand_ipv6(&h).unwrap_or(h));
    recompose(&p)
}

/// Join the parts, each written as given.
pub(super) fn recompose(p: &Parts) -> String {
    let mut out = String::new();
    if let Some(s) = &p.scheme {
        out.push_str(s);
        out.push(':');
    }
    if let Some(h) = &p.host {
        out.push_str("//");
        if let Some(u) = &p.userinfo {
            out.push_str(u);
            out.push('@');
        }
        out.push_str(h);
        if let Some(port) = &p.port {
            out.push(':');
            out.push_str(port);
        }
    }
    out.push_str(&path_text(p));
    if let Some(q) = &p.query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = &p.fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// The normalized string form (`toString`): normalization + the IPv6-expansion host quirk.
pub(super) fn to_string_normalized(p: &Parts) -> String {
    let mut n = normalize(p);
    n.host = p.host.as_deref().map(norm_host_tostring);
    recompose(&n)
}

// ── resolution (RFC 3986 §5.2) ──────────────────────────────────────────────────────────────────

/// Resolve `r` against absolute `base` (strict, no backward-compat scheme trick). The caller has
/// verified `base.scheme.is_some()`. Output components are RAW (normalization happens at the
/// getter/toString layer, matching the twin).
pub(super) fn resolve(base: &Parts, r: &Parts) -> Parts {
    let (scheme, fragment) = (r.scheme.clone().or(base.scheme.clone()), r.fragment.clone());
    if r.scheme.is_some() || r.host.is_some() {
        return Parts {
            scheme,
            path: remove_dot_segments(&r.path, false, r.host.is_some()),
            ..r.clone()
        };
    }
    let (path, query) = if r.path.is_empty() {
        let query = r.query.clone().or_else(|| base.query.clone());
        (base.path.clone(), query)
    } else if r.path.starts_with('/') {
        let path = remove_dot_segments(&r.path, false, base.host.is_some());
        (path, r.query.clone())
    } else {
        (merged_path(base, &r.path), r.query.clone())
    };
    Parts {
        path,
        query,
        fragment,
        ..base.clone()
    }
}

/// A relative-path reference merged with the base path (RFC 3986 §5.2.3) and folded. The twin puts a dot
/// segment in front of a leading empty segment that an empty one, or without a host nothing, follows.
fn merged_path(base: &Parts, rpath: &str) -> String {
    let has_host = base.host.is_some();
    let merged = match base.path.rfind('/') {
        Some(i) => format!("{}{rpath}", &base.path[..=i]),
        None if has_host => format!("/{rpath}"),
        None => rpath.to_string(),
    };
    let (root, body) = match merged.strip_prefix('/') {
        Some(body) => ("/", body),
        None => ("", merged.as_str()),
    };
    let folded = fold_segments(body, false, has_host);
    let dot = match folded.as_slice() {
        [""] => !root.is_empty() && !has_host,
        ["", "", ..] => true,
        _ => false,
    };
    format!("{root}{}{}", if dot { "./" } else { "" }, folded.join("/"))
}
