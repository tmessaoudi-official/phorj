//! JSON-RPC plumbing for the server — response envelopes, id/number/URI readers and the JSON
//! string escaper. Split from `mod.rs` per Invariant 13; every child module reaches them as
//! `super::…`, which resolves through the parent's `use`.

use super::Out;
use crate::json::Json;

/// Build a JSON-RPC success response for request `id` with a raw `result` JSON fragment.
pub(super) fn response(id: Option<&Json>, result: &str) -> Out {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{result}}}",
        id_json(id)
    )
}

/// Build a JSON-RPC error response.
pub(super) fn error_response(id: &Json, code: i64, message: &str) -> Out {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{code},\"message\":\"{}\"}}}}",
        id_json(Some(id)),
        escape(message)
    )
}

/// Render an `id` (a number or string) back into the response; `null` if absent.
pub(super) fn id_json(id: Option<&Json>) -> String {
    match id {
        Some(Json::Num(n)) => format!("{}", *n as i64),
        Some(Json::Str(s)) => format!("\"{}\"", escape(s)),
        _ => "null".to_string(),
    }
}

/// Read a JSON number as a `u32` (LSP positions are non-negative integers).
pub(super) fn num(j: Option<&Json>) -> Option<u32> {
    match j {
        Some(Json::Num(n)) if *n >= 0.0 => Some(*n as u32),
        _ => None,
    }
}

/// The file a document URI names, when there is one. A client writes a space as `%20`, and may write
/// more characters that way than it has to.
pub(crate) fn uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    let path = uri.strip_prefix("file://").map(percent_decoded);
    let path = path.unwrap_or_else(|| uri.to_string());
    // `file:///C:/x` names `C:/x`.
    let drive = |p: &str| p.as_bytes().get(2) == Some(&b':') && p.starts_with('/');
    let path = path
        .get(1..)
        .filter(|_| cfg!(windows) && drive(&path))
        .unwrap_or(&path);
    let p = std::path::PathBuf::from(path);
    p.is_file().then_some(p)
}

/// The document URI of `path`, spelled as RFC 3986 asks: anything but letters, digits, `-._~` and `/`
/// is escaped (`:` stays too, for a drive).
pub(crate) fn path_to_uri(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let text = if cfg!(windows) {
        format!("/{}", text.replace('\\', "/"))
    } else {
        text.into_owned()
    };
    let mut out = String::from("file://");
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                out.push(char::from(b));
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `text` with each `%XX` read back; one that is no escape, or gives no text, stays as written.
fn percent_decoded(text: &str) -> String {
    let hex = |b: Option<&u8>| b.and_then(|b| char::from(*b).to_digit(16));
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (Some(a), Some(b)) if bytes[i] == b'%' => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// The project files around the document `first`, as URIs, then every open one of `open`, each file
/// once: an open document keeps the spelling its client gave it.
pub(super) fn project_uris<'a>(first: &str, open: impl Iterator<Item = &'a String>) -> Vec<String> {
    let open: Vec<&String> = open.collect();
    let known: Vec<std::path::PathBuf> = open.iter().filter_map(|u| uri_to_path(u)).collect();
    let mut files: Vec<String> = uri_to_path(first)
        .map(|p| crate::loader::project_phg_files(&p))
        .unwrap_or_default()
        .iter()
        .filter(|p| !known.contains(p))
        .map(|p| path_to_uri(p))
        .collect();
    files.extend(open.into_iter().cloned());
    files.sort();
    files.dedup();
    files
}

pub(super) fn doc_uri(msg: &Json) -> Option<String> {
    msg.get("params")
        .and_then(|p| p.get("textDocument"))
        .and_then(|td| td.get("uri"))
        .and_then(Json::as_str)
        .map(str::to_string)
}

/// Minimal JSON string escaping for outbound message bodies (a local copy — `diagnostic::json_escape`
/// is private). Covers the control + quote/backslash set LSP message text needs.
pub(super) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
