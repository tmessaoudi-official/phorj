//! `Core.Native.Http.parseRequest` (DEC-338) — the whole wire→`Request` parse, nativized to flip
//! the `queryparse` 0.10× perf loss (the phorj `Request.parse` was interpreter-bound, one full
//! bag-graph build per parse). This Rust twin and the PHP twin `__phorj_http_parse_request`
//! (`src/transpile/runtime_php_http.rs`) build the IDENTICAL object graph — change BOTH or neither.
//!
//! It is a line-for-line port of the former phorj `Request.parse` body + its private helpers
//! (`headerPairs`/`cookiePairs`/`multipartFields`/`boundaryOf`) in `cli::http_request_prelude`, so
//! every phorj op is mirrored by the exact Rust twin of that op's native: `Bytes.find`→windows,
//! `Bytes.toString ?? ""`→`from_utf8().unwrap_or("")`, `Bytes.slice`→byte range, `String.indexOf`
//! →`str::find` (byte offset), `String.substring`→byte slicing at the ASCII delimiter, `String.trim`
//! →`str::trim` (Unicode White_Space, matching `__phorj_text_trim`), `String.lowerCase`
//! →`to_ascii_lowercase`. The bags are hand-built [`Value::Instance`]s of the (kept) prelude classes;
//! field access is runtime-slot-resolved (`value::types` doc), so they are method-dispatchable
//! identically to phorj-constructed ones.
//!
//! `null` (→ `Value::Null`) = malformed/oversize (the eager D8a contract — NEVER a fault, so the
//! serve bridge 400s it); a spill-store IO failure is the sole genuine `Err` (an ambient error).
use super::head::{line_end, lines, name_and_value, Head};
use super::multipart::Part;
use super::query::{find, parse_query, room_for, Bag, Sent};
use super::{parse_multipart, stash_decision, MAX_FIELDS};
use crate::value::{
    alloc, keep_spare, library, library_object_of, place, spare, Fields, Library, Value,
};
use std::rc::Rc;

/// The fields of the prelude's `Request`, sorted.
pub(super) const REQUEST_FIELDS: [&str; 12] = [
    "attributes",
    "body",
    "cookies",
    "files",
    "form",
    "headers",
    "localPort",
    "method",
    "path",
    "query",
    "rawHeaderLines",
    "rawTarget",
];

/// `b""` when spilled (`handle >= 0`), else the raw bytes inline — the phorj `if (stash >= 0) { b"" }`.
pub(super) fn inline_bytes(handle: i64, bytes: &[u8]) -> Value {
    if handle >= 0 || bytes.is_empty() {
        return NO_BYTES.with(Value::clone);
    }
    Value::Bytes(Rc::new(bytes.to_vec()))
}

/// The head of a request, parted from the body by the first empty line; where its first line ends; and the body.
fn head_and_body(raw: &[u8]) -> Option<(&[u8], usize, &[u8])> {
    let line = line_end(raw)?;
    let mut at = line;
    while !raw[at + 2..].starts_with(b"\r\n") {
        at += 2 + line_end(&raw[at + 2..])?;
    }
    Some((&raw[..at], line, &raw[at + 4..]))
}

/// Whether `s` holds more pairs than a request may ([`MAX_FIELDS`]).
fn too_many(s: &str, separator: u8) -> bool {
    s.len() > MAX_FIELDS && separators(s, separator) > MAX_FIELDS
}

fn separators(s: &str, separator: u8) -> usize {
    s.bytes().filter(|b| *b == separator).count()
}

/// Non-file parts fold into the form bag (values verbatim, NOT urlencoded).
fn multipart_fields(parts: &[Part]) -> Result<Bag, String> {
    let mut out = Bag::default();
    for p in parts.iter().filter(|p| p.file_name.is_empty()) {
        let val = std::str::from_utf8(p.content).unwrap_or("");
        out.add(Sent::plain(&p.name), Sent::plain(val))?;
    }
    Ok(out)
}

/// Whether `content_type` starts with the media type `kind`, whatever the case of its letters.
fn is_media_type(content_type: &str, kind: &str) -> bool {
    let start = content_type.as_bytes().get(..kind.len());
    start.is_some_and(|s| s.eq_ignore_ascii_case(kind.as_bytes()))
}

/// `Request.boundaryOf` — the `boundary=` parameter of a multipart content-type (`""` when absent). The
/// name may be in any case; the boundary itself is taken as written.
fn boundary_of(content_type: &str) -> String {
    let Some(b) = content_type.to_ascii_lowercase().find("boundary=") else {
        return String::new();
    };
    let rest = &content_type[b + "boundary=".len()..];
    if let Some(inner) = rest.strip_prefix('"') {
        return match inner.find('"') {
            Some(q) => inner[..q].to_string(),
            None => String::new(),
        };
    }
    match rest.find(';') {
        Some(semi) => rest[..semi].trim().to_string(),
        None => rest.trim().to_string(),
    }
}

/// The `parseRequest(bytes) -> Request?` native (interpreter AND VM share this one body).
pub(super) fn native_parse_request(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Bytes(raw)] => Ok(parse_request(raw)?.unwrap_or(Value::Null)),
        _ => Err("Http.parseRequest expects (bytes)".into()),
    }
}

thread_local! {
    static NO_BYTES: Value = Value::Bytes(Rc::default());
    static NO_ITEMS: Value = Value::List(Rc::default());
}

/// The empty list, which all requests share, as `no_values` is.
pub(super) fn no_items() -> Value {
    NO_ITEMS.with(Value::clone)
}

pub(super) fn param_bag(data: Bag) -> Value {
    library!(ParamBag {
        data: data.into_value()
    })
}

/// What a request with a body has in its fields `body`, `files` and `form`. `None`: malformed.
fn body_fields(content_type: &str, sent: &[u8]) -> Result<Option<[(usize, Value); 3]>, String> {
    alloc::admit::<[u8; 4]>(sent.len())?; // the body and each part of it, taken out and kept

    // Body stash: -2 oversize (malformed), -1 inline, else a spill handle.
    let stash = stash_decision(sent)?;
    if stash == -2 {
        return Ok(None);
    }
    // Form + files by content type (urlencoded + multipart, D8c/D8d).
    let mut form = Bag::default();
    let mut items: Vec<Value> = Vec::new();
    let mut names: Vec<Value> = Vec::new();
    if is_media_type(content_type, "application/x-www-form-urlencoded") {
        let sent = std::str::from_utf8(sent).unwrap_or("");
        if too_many(sent, b'&') {
            return Ok(None);
        }
        form = parse_query(sent)?;
    }
    if is_media_type(content_type, "multipart/form-data") {
        let boundary = boundary_of(content_type);
        if boundary.is_empty() {
            return Ok(None);
        }
        let Some(parts) = parse_multipart(sent, &boundary) else {
            return Ok(None);
        };
        form = multipart_fields(&parts)?;
        for p in parts.into_iter().filter(|p| !p.file_name.is_empty()) {
            let fh = stash_decision(p.content)?;
            if fh == -2 {
                return Ok(None);
            }
            items.push(library!(UploadedFile {
                contentType: Value::Str(p.content_type.into()),
                inline: inline_bytes(fh, p.content),
                name: Value::Str(p.file_name.into()),
                size: Value::Int(p.content.len() as i64),
                spillHandle: Value::Int(fh)
            }));
            names.push(Value::Str(p.name.into()));
        }
    }
    let body = library!(RequestBody {
        cachedJson: Value::Null,
        inline: inline_bytes(stash, sent),
        spillHandle: Value::Int(stash)
    });
    let files = library!(FileBag {
        fieldNames: Value::List(Rc::new(names)),
        items: Value::List(Rc::new(items))
    });
    Ok(Some([(1, body), (3, files), (4, param_bag(form))]))
}

/// `None`: malformed.
pub(super) fn parse_request(raw: &Rc<Vec<u8>>) -> Result<Option<Value>, String> {
    let Some((head, line, sent)) = head_and_body(raw) else {
        return Ok(None);
    };
    let Ok(text_of_head) = std::str::from_utf8(head) else {
        return Ok(None);
    };
    let mut words = text_of_head[..line].split(' ');
    let (Some(method), Some(target)) = (words.next(), words.next()) else {
        return Ok(None);
    };

    // Every limit is checked here: what the fields are made of later cannot be refused any more.
    let header_lines = (line < head.len()).then(|| line + 2..head.len());
    let (mut count, mut cookies, mut content_type) = (0, 0, None);
    for line in lines(header_lines.clone().map(|at| &text_of_head[at])) {
        count += 1;
        match name_and_value(line) {
            Some((name, value)) if name.eq_ignore_ascii_case("cookie") => {
                cookies += separators(value, b';') + 1;
            }
            Some((name, value)) if name.eq_ignore_ascii_case("content-type") => {
                content_type.get_or_insert(value);
            }
            _ => {}
        }
    }
    let mark = find(target, b'?');
    let query = mark.map_or(target.len(), |at| at + 1);
    if count > MAX_FIELDS || cookies > MAX_FIELDS + 1 || too_many(&target[query..], b'&') {
        return Ok(None);
    }
    let made = match sent {
        [] => None,
        _ => match body_fields(content_type.unwrap_or(""), sent)? {
            Some(made) => Some(made),
            None => return Ok(None),
        },
    };

    let from = method.len() + 1;
    let source = Head {
        // Without its body the request is little more than its head.
        sent: match sent {
            [] => Rc::clone(raw),
            _ => Rc::new(alloc::collect(head.len(), 0, head.iter().copied())?),
        },
        target: from..from + target.len(),
        path_end: from + mark.unwrap_or(target.len()),
        query: from + query,
        lines: header_lines,
    };
    room_for(method)?;
    let source = Rc::new(source);
    let small = made.is_none() && source.is_small();
    let used = small.then(|| spare(Library::Request)).flatten();
    let mut request = used.unwrap_or_else(|| {
        let fields = REQUEST_FIELDS.iter().map(|_| None).collect();
        let fields = Fields::Later(fields, Rc::clone(&source) as _);
        library_object_of(Library::Request, &REQUEST_FIELDS, fields)
    });
    if let Some(new) = Rc::get_mut(&mut request) {
        let fields = new.fields.get_mut();
        fields.iter_mut().for_each(|field| *field = None);
        if let Fields::Later(_, from) = fields {
            *from = source;
        }
        place::fill(
            fields[6].insert(Value::Unit),
            Value::Int(i64::from(super::local_port())),
        );
        place::text(fields[7].insert(Value::Unit), method);
        for (slot, v) in made.into_iter().flatten() {
            fields[slot] = Some(v);
        }
    }
    if small {
        keep_spare(Library::Request, &request);
    }
    Ok(Some(Value::Instance(request)))
}
