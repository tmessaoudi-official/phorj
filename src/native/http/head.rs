//! The head of a request: its lines, and the fields of the `Request` that come from them.

use super::query::{decode_path, find, no_values, parse_query, text, Bag, Sent};
use super::request::{inline_bytes, no_items, param_bag, REQUEST_FIELDS};
use crate::scan::{first, is};
use crate::value::{
    alloc, library, library_object_later, place, spare, LaterFields, Library, Part, Value,
};
use std::ops::Range;
use std::rc::Rc;

/// Where the first `\r\n` of `bytes` begins.
pub(super) fn line_end(bytes: &[u8]) -> Option<usize> {
    let mut from = 0;
    loop {
        let at = from + first(&bytes[from..], |word| is(word, b'\r'))?;
        if bytes.get(at + 1) == Some(&b'\n') {
            return Some(at);
        }
        from = at + 1;
    }
}

/// The name of a header line and its value, both without the blanks around them. `None`: it has no colon.
pub(super) fn name_and_value(line: &str) -> Option<(&str, &str)> {
    let colon = find(line, b':')?;
    let value = &line[colon + 1..];
    let value = value.strip_prefix(' ').unwrap_or(value);
    Some((trimmed(&line[..colon]), trimmed(value)))
}

/// `s.trim()`, which looks for every blank there is; most often there is none at either end.
#[inline]
fn trimmed(s: &str) -> &str {
    let ends = s.as_bytes().first().zip(s.as_bytes().last());
    match ends {
        Some((b'!'..=b'~', b'!'..=b'~')) => s,
        _ => s.trim(),
    }
}

/// The lines of `text`, which `\r\n` parts.
pub(super) fn lines(text: Option<&str>) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let text = rest?;
        let end = line_end(text.as_bytes());
        rest = end.map(|end| &text[end + 2..]);
        Some(&text[..end.unwrap_or(text.len())])
    })
}

/// A checked request without a body, or what is left to make of one with a body. A handler reads a few of the
/// fields, so each is made when it is read; that none is over a limit or malformed was seen when the request came.
#[derive(Debug)]
pub(super) struct Head {
    /// What was sent, up to its body at least. The head is UTF-8, and each place below is between two characters.
    pub(super) sent: Rc<Vec<u8>>,
    /// Where the target is, and where its query begins: after the `?`, or at the end.
    pub(super) target: Range<usize>,
    pub(super) path_end: usize,
    pub(super) query: usize,
    /// The header lines, if there are any.
    pub(super) lines: Option<Range<usize>>,
}

/// A larger request is freed as soon as the program is done with it, and nothing of it is used again.
const KEPT: usize = 4096;

impl Head {
    /// Whether the objects made of it may stay for the next request ([`crate::value::keep_spare`]).
    pub(super) fn is_small(&self) -> bool {
        self.sent.capacity() <= KEPT
    }

    fn text(&self, at: Range<usize>) -> &str {
        let text = self.sent.get(at).map(std::str::from_utf8);
        text.and_then(Result::ok).unwrap_or_default()
    }

    fn lines(&self) -> impl Iterator<Item = &str> {
        lines(self.lines.clone().map(|at| self.text(at)))
    }

    /// The query, without its `?`.
    pub(super) fn query(&self) -> &str {
        self.text(self.query..self.target.end)
    }

    /// The headers, each name and value as it came.
    pub(super) fn headers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lines().filter_map(name_and_value)
    }

    /// The cookies: the pieces of the `cookie` headers, split on `;`, at the FIRST `=` only, names
    /// case-SENSITIVE, values verbatim.
    pub(super) fn cookies(&self) -> impl Iterator<Item = (&str, &str)> {
        let cookies = self
            .headers()
            .filter(|(name, _)| name.eq_ignore_ascii_case("cookie"));
        let pieces = cookies.flat_map(|(_, line)| line.split(';').map(str::trim));
        let pieces = pieces.filter(|piece| !piece.is_empty());
        pieces.map(|piece| piece.split_once('=').unwrap_or((piece, "")))
    }
}

/// The maps of the bags are the parts of a head.
pub(super) const QUERY: Part = Part::First;
pub(super) const HEADERS: Part = Part::Second;
pub(super) const COOKIES: Part = Part::Third;

impl Head {
    /// The map of the bag `part`.
    fn bag(&self, part: Part) -> Result<Bag, String> {
        Ok(match part {
            QUERY => parse_query(self.query())?,
            HEADERS => {
                let mut out = Bag::again();
                for (name, value) in self.headers() {
                    out.add_lower(name, Sent::plain(value))?;
                }
                out
            }
            COOKIES => {
                let mut out = Bag::again();
                for (name, value) in self.cookies() {
                    out.add(Sent::plain(name), Sent::plain(value))?;
                }
                out
            }
        })
    }
}

/// A bag whose map is still to be made: most are asked for one name and answer from the text ([`super::lookup`]).
fn bag_object(to: &mut Value, class: Library, source: Rc<Head>, part: Part) {
    let keep = source.is_small();
    let (bag, held) = library_object_later(class, &["data"], source, part, keep);
    place::fill(to, Value::Instance(bag));
    if let Some(map) = held {
        Bag::done_with(map);
    }
}

impl LaterFields for Head {
    fn make_part(self: Rc<Self>, part: Part, to: &mut Value) -> Result<(), String> {
        place::give(to, self.bag(part)?.into_value());
        Ok(())
    }

    fn make(self: Rc<Self>, slot: usize, to: &mut Value) -> Result<(), String> {
        let made = match REQUEST_FIELDS[slot] {
            "query" => {
                bag_object(to, Library::ParamBag, self, QUERY);
                return Ok(());
            }
            "headers" => {
                bag_object(to, Library::HeaderBag, self, HEADERS);
                return Ok(());
            }
            "cookies" => {
                bag_object(to, Library::ParamBag, self, COOKIES);
                return Ok(());
            }
            "path" => {
                let path = self.text(self.target.start..self.path_end);
                Value::Str(decode_path(path)?)
            }
            "attributes" => {
                // What the program puts there may be large: its request is not kept.
                spare(Library::Request);
                library!(AttrBag { data: no_values() })
            }
            "rawTarget" => Value::Str(text(self.text(self.target.clone()))?),
            "rawHeaderLines" => {
                let mut out = Vec::new();
                for line in self.lines() {
                    alloc::push(&mut out, Value::Str(text(line)?))?;
                }
                Value::List(Rc::new(out))
            }
            // These are made at once for a request with a body.
            "form" => param_bag(Bag::default()),
            "files" => library!(FileBag {
                fieldNames: no_items(),
                items: no_items()
            }),
            "body" => {
                // A program may set `cachedJson`: as with the attributes.
                spare(Library::Request);
                library!(RequestBody {
                    cachedJson: Value::Null,
                    inline: inline_bytes(-1, b""),
                    spillHandle: Value::Int(-1)
                })
            }
            other => unreachable!("`Request.{other}` is set when the request comes"),
        };
        place::give(to, made);
        Ok(())
    }
}
