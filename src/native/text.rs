use crate::phstr::PhStr;
use crate::value::{alloc, Value};
// The `String.format` renderer lives in the sibling `text_format` module (M-Decomp, Invariant 13);
// `text_natives()` below registers it as `Core.String.format`.

pub(super) fn text_len(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::Int(s.char_count() as i64)), // DEC-677: codepoints, cached
        _ => Err("String.length expects (string)".into()),
    }
}
pub(super) fn text_upper(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            alloc::admit::<u8>(s.len())?;
            Ok(Value::Str(s.to_ascii_uppercase().into()))
        }
        _ => Err("String.upperCase expects (string)".into()),
    }
}
pub(super) fn text_lower(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            alloc::admit::<u8>(s.len())?;
            Ok(Value::Str(s.to_ascii_lowercase().into()))
        }
        _ => Err("String.lowerCase expects (string)".into()),
    }
}
pub(super) fn text_trim(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => alloc::text(s.trim()),
        _ => Err("String.trim expects (string)".into()),
    }
}
pub(super) fn text_contains(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(sub)] => Ok(Value::Bool(s.contains(sub.as_str()))),
        _ => Err("String.contains expects (string, string)".into()),
    }
}
// ASCII-oriented like the rest of Core.Text (PHP under `-n` has no mbstring). `reverse` reverses by
// chars (== bytes for ASCII, matching PHP `strrev`); `equalsIgnoreCase`/`containsIgnoreCase` fold only
// ASCII letters (== PHP `strcasecmp`/`stripos` in the C locale). Non-ASCII is a documented edge.
pub(super) fn text_reverse(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            let mut out = alloc::string(s.len())?;
            out.extend(s.chars().rev());
            Ok(Value::Str(out.into()))
        }
        _ => Err("String.reverse expects (string)".into()),
    }
}
pub(super) fn text_equals_ignore_case(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(a), Value::Str(b)] => Ok(Value::Bool(a.eq_ignore_ascii_case(b))),
        _ => Err("String.equalsIgnoreCase expects (string, string)".into()),
    }
}
pub(super) fn text_contains_ignore_case(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(h), Value::Str(n)] => {
            alloc::admit::<u8>(h.len().saturating_add(n.len()))?;
            let found = h.to_ascii_lowercase().contains(&n.to_ascii_lowercase());
            Ok(Value::Bool(found))
        }
        _ => Err("String.containsIgnoreCase expects (string, string)".into()),
    }
}
pub(super) fn text_split(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(sep)] => {
            // An empty separator is ill-defined and FAULTS (output-parity pass 2026-07-05): PHP
            // `explode("")` hard-throws `ValueError`, while Rust `str::split("")` would return a
            // per-char-with-empty-ends list — a byte-identity break. To split into characters use
            // `String.characters` (code-point-safe).
            if sep.is_empty() {
                return Err("String.split: separator must not be empty".into());
            }
            let parts = alloc::texts(s.split(sep.as_str()))?;
            Ok(Value::List(std::rc::Rc::new(parts)))
        }
        _ => Err("String.split expects (string, string)".into()),
    }
}
/// `String.characters(string) -> List<string>` — each Unicode CODE POINT as its own one-char string
/// (`"café"` → `["c","a","f","é"]`, not broken UTF-8). The named, code-point-safe way to split into
/// characters (parallels `String.lines`); `split(s, "")` faults. Empty string → empty list. Erases to
/// PHP `preg_split('//u', …, PREG_SPLIT_NO_EMPTY)` (code points without mbstring — same kernel as
/// `__phorj_text_reverse`).
pub(super) fn text_characters(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::List(std::rc::Rc::new(alloc::collect(
            s.char_count(),
            0,
            s.chars()
                .map(|c| Value::Str(crate::phstr::PhStr::new(c.encode_utf8(&mut [0u8; 4])))),
        )?))),
        _ => Err("String.characters expects (string)".into()),
    }
}
/// `String.chunk(string, int) -> List<string>` — consecutive pieces of `n` CODE POINTS (last may be
/// shorter), the string twin of `List.chunk`. Code-point-based (like `String.characters`), NOT PHP
/// `str_split`'s bytes: byte chunks would split multibyte mid-code-point into broken strings, which a
/// valid-UTF-8 `PhStr` cannot even hold. `n < 1` FAULTS on both backends (charter §3, mirrors
/// `List.chunk` / PHP `array_chunk`); empty string → empty list (PHP 8.5 `str_split("")`). Erases to
/// the gated `__phorj_str_chunk` (`src/transpile/text_split_php.rs`: one 64 KB block at a time).
pub(super) fn text_chunk(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Int(n)] => {
            if *n < 1 {
                return Err("String.chunk size must be at least 1".into());
            }
            let size = *n as usize;
            let mut rest = s.as_str();
            let groups = alloc::texts(std::iter::from_fn(|| {
                let end = rest
                    .char_indices()
                    .nth(size)
                    .map_or(rest.len(), |(at, _)| at);
                let (group, after) = rest.split_at(end);
                rest = after;
                (!group.is_empty()).then_some(group)
            }))?;
            Ok(Value::List(std::rc::Rc::new(groups)))
        }
        _ => Err("String.chunk expects (string, int)".into()),
    }
}

/// Fault texts the PHP leg raises word for word (`transpile/text_edge_php.rs`, DEC-632).
const FAULT_SPLIT_ONCE: &str = "String.splitOnce: separator must not be empty";

pub(super) fn text_split_once(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // Split on the FIRST occurrence → `[head, tail]`; `[whole]` (1 elem) if `sep` is absent.
        // Matches PHP `explode($sep, $s, 2)`, which refuses an empty separator (DEC-632).
        [Value::Str(s), Value::Str(sep)] => {
            if sep.is_empty() {
                return Err(FAULT_SPLIT_ONCE.into());
            }
            let parts: Vec<Value> = match s.split_once(sep.as_str()) {
                Some((head, tail)) => vec![alloc::text(head)?, alloc::text(tail)?],
                None => vec![Value::Str(s.clone())],
            };
            Ok(Value::List(std::rc::Rc::new(parts)))
        }
        _ => Err("String.splitOnce expects (string, string)".into()),
    }
}
// `capitalize(string) -> string` — uppercase the first character if it is an ASCII lowercase letter,
// else unchanged. Byte-for-byte PHP `ucfirst` (which only upcases a leading a-z byte; a multibyte first
// codepoint is left as-is). ASCII-scoped, like `upper`/`reverse` — documented (no mbstring under `php -n`).
pub(super) fn text_capitalize(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            let out = match s.as_bytes().first() {
                Some(b) if b.is_ascii_lowercase() => {
                    alloc::admit::<u8>(s.len())?;
                    let mut v = s.as_bytes().to_vec();
                    v[0] = b - 32;
                    String::from_utf8(v)
                        .expect("only a leading ASCII byte was changed")
                        .into()
                }
                _ => s.clone(),
            };
            Ok(Value::Str(out))
        }
        _ => Err("String.capitalize expects (string)".into()),
    }
}

// `capitalizeWords(string) -> string` — uppercase the first ASCII letter of each word (a word starts at
// string start or after a whitespace byte ` \t\r\n\f\v`). Byte-for-byte PHP `ucwords` (ASCII-scoped,
// like `capitalize`/`upper` — documented; no mbstring under `php -n`).
pub(super) fn text_capitalize_words(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            alloc::admit::<u8>(s.len())?;
            let mut v = s.as_bytes().to_vec();
            let mut prev_delim = true; // string start counts as a word boundary
            for b in v.iter_mut() {
                if prev_delim && b.is_ascii_lowercase() {
                    *b -= 32;
                }
                prev_delim = matches!(*b, b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0x0b);
            }
            Ok(Value::Str(
                String::from_utf8(v)
                    .expect("only ASCII letters were changed")
                    .into(),
            ))
        }
        _ => Err("String.capitalizeWords expects (string)".into()),
    }
}

// `translate(string, from, to) -> string` — each character of `from` becomes the character at the same
// place in `to` (DEC-864); the shorter of the two bounds the pairs, and a character written twice in
// `from` takes its last pair, as in PHP's `strtr`, which counts bytes.
pub(super) fn text_translate(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(from), Value::Str(to)] => {
            let mut ascii: [char; 128] = std::array::from_fn(|i| char::from(i as u8));
            let mut rest: std::collections::HashMap<char, char> = std::collections::HashMap::new();
            for (a, b) in from.chars().zip(to.chars()) {
                match ascii.get_mut(a as usize) {
                    Some(slot) => *slot = b,
                    None => {
                        rest.insert(a, b);
                    }
                }
            }
            let of = |c: char| match ascii.get(c as usize) {
                Some(b) => *b,
                None => rest.get(&c).copied().unwrap_or(c),
            };
            let mut out = alloc::string(s.len())?;
            for c in s.chars() {
                alloc::reserve_str(&mut out, 4)?;
                out.push(of(c));
            }
            Ok(Value::Str(out.into()))
        }
        _ => Err("String.translate expects (string, string, string)".into()),
    }
}
// `lines(string) -> List<string>` — split on `\n` (an embedded `\r` is left in the line, matching PHP
// `explode("\n", s)`). An empty string → `[""]`; a trailing `\n` → a trailing `""` (explode semantics).
pub(super) fn text_lines(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            let parts = alloc::texts(s.split('\n'))?;
            Ok(Value::List(std::rc::Rc::new(parts)))
        }
        _ => Err("String.lines expects (string)".into()),
    }
}
pub(super) fn text_join(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(items), Value::Str(sep)] => {
            let mut parts: Vec<&str> = alloc::vec(items.len())?;
            for it in items.iter() {
                match it {
                    Value::Str(s) => parts.push(s.as_str()),
                    other => {
                        return Err(format!(
                            "String.join expects List<string>, found element of type {}",
                            other.type_name()
                        ))
                    }
                }
            }
            Ok(Value::Str(alloc::joined(&parts, sep)?.into()))
        }
        _ => Err("String.join expects (List<string>, string)".into()),
    }
}
pub(super) fn text_replace(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // DEC-559: an empty needle is a no-op, like PHP's `str_replace` (Rust's `str::replace` would
        // insert the replacement between every character).
        [Value::Str(s), Value::Str(from), Value::Str(_)] if from.is_empty() => {
            Ok(Value::Str(s.clone()))
        }
        [Value::Str(s), Value::Str(from), Value::Str(to)] => {
            Ok(Value::Str(alloc::replaced(s, from, to)?.into()))
        }
        _ => Err("String.replace expects (string, string, string)".into()),
    }
}
pub(super) fn text_starts_with(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(pre)] => Ok(Value::Bool(s.starts_with(pre.as_str()))),
        _ => Err("String.startsWith expects (string, string)".into()),
    }
}
pub(super) fn text_ends_with(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(suf)] => Ok(Value::Bool(s.ends_with(suf.as_str()))),
        _ => Err("String.endsWith expects (string, string)".into()),
    }
}
/// DEC-256 — codepoint count (transpilable tier: PHP leg is PCRE-`/us`).
pub(super) fn text_codepoint_length(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::Int(s.chars().count() as i64)),
        _ => Err("String.codepointLength expects (string)".into()),
    }
}

/// DEC-256 — the codepoints as their scalar values (transpilable via the gated PHP helper).
pub(super) fn text_codepoints(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::List(std::rc::Rc::new(alloc::collect(
            s.char_count(),
            0,
            s.chars().map(|c| Value::Int(c as i64)),
        )?))),
        _ => Err("String.codepoints expects (string)".into()),
    }
}

/// Room for `s` with `cased` in place of each character.
fn room_for_case<I: Iterator<Item = char>>(s: &str, cased: fn(char) -> I) -> Result<(), String> {
    let size = if s.is_ascii() {
        s.len()
    } else {
        s.chars().flat_map(cased).map(char::len_utf8).sum()
    };
    // Written into a buffer as long as `s`, which grows when that is not enough.
    alloc::admit::<u8>(if size > s.len() { 2 * size } else { s.len() })
}

/// DEC-256 — FULL Unicode case mapping (native-only: one-to-many expansions like ß→SS).
pub(super) fn text_unicode_upper(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            room_for_case(s, char::to_uppercase)?;
            Ok(Value::Str(s.to_uppercase().into()))
        }
        _ => Err("String.unicodeUpper expects (string)".into()),
    }
}

pub(super) fn text_unicode_lower(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            room_for_case(s, char::to_lowercase)?;
            Ok(Value::Str(s.to_lowercase().into()))
        }
        _ => Err("String.unicodeLower expects (string)".into()),
    }
}

/// DEC-256 — UAX #29 extended grapheme clusters (native-only; `unicode-segmentation`).
#[cfg(feature = "unicode")]
pub(super) fn text_grapheme_length(args: &[Value], _: &mut String) -> Result<Value, String> {
    use unicode_segmentation::UnicodeSegmentation;
    match args {
        [Value::Str(s)] => Ok(Value::Int(s.graphemes(true).count() as i64)),
        _ => Err("String.graphemeLength expects (string)".into()),
    }
}

#[cfg(feature = "unicode")]
pub(super) fn text_graphemes(args: &[Value], _: &mut String) -> Result<Value, String> {
    use unicode_segmentation::UnicodeSegmentation;
    match args {
        [Value::Str(s)] => Ok(Value::List(std::rc::Rc::new(alloc::texts(
            s.graphemes(true),
        )?))),
        _ => Err("String.graphemes expects (string)".into()),
    }
}

pub(super) fn text_repeat(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // PHP `str_repeat` requires count >= 0 (a `ValueError` otherwise); a negative count faults
        // cleanly here (EV-7 — never panic; `n as usize` on a negative i64 would be a huge alloc).
        [Value::Str(s), Value::Int(n)] => {
            if *n < 0 {
                return Err("String.repeat count must be >= 0".into());
            }
            Ok(Value::Str(alloc::repeated(s, *n as usize)?.into()))
        }
        _ => Err("String.repeat expects (string, int)".into()),
    }
}
/// Pads `s` to `width` characters (DEC-775 (2); `__phorj_text_pad` in the generated PHP): unchanged when
/// it is already that wide, else `pad` repeated, its last copy cut to fit, on the left or the right. An
/// empty pad faults, as PHP's `str_pad` does.
pub(super) fn text_pad(s: &PhStr, width: i64, pad: &str, left: bool) -> Result<Value, String> {
    let missing = width.saturating_sub(super::text_substring::cp_len(s));
    let Ok(missing @ 1..) = usize::try_from(missing) else {
        return Ok(Value::Str(s.clone()));
    };
    if pad.is_empty() {
        return Err("String.pad: pad string must not be empty".into());
    }
    let count = pad.chars().count();
    let rest = pad
        .char_indices()
        .nth(missing % count)
        .map_or(0, |(end, _)| end);
    let whole = missing / count;
    let fill = alloc::product(pad.len(), whole)?.saturating_add(rest);
    let mut out = alloc::string(fill.saturating_add(s.len()))?;
    if !left {
        out.push_str(s);
    }
    for _ in 0..whole {
        out.push_str(pad);
    }
    out.push_str(&pad[..rest]);
    if left {
        out.push_str(s);
    }
    Ok(Value::Str(out.into()))
}
pub(super) fn text_pad_left(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Int(w), Value::Str(p)] => text_pad(s, *w, p, true),
        _ => Err("String.padLeft expects (string, int, string)".into()),
    }
}
pub(super) fn text_pad_right(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Int(w), Value::Str(p)] => text_pad(s, *w, p, false),
        _ => Err("String.padRight expects (string, int, string)".into()),
    }
}
/// `indexOf(string, string) -> int?` — the codepoint offset of the first occurrence of `needle`, else
/// `null` (PHP `strpos`, mapped from `false`). An empty needle is `0` (PHP 8 + Rust `find` agree).
pub(super) fn text_index_of(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(needle)] => Ok(s
            .find(needle.as_str()) // DEC-677: a codepoint offset (bytes when ASCII)
            .map_or(Value::Null, |i| {
                Value::Int(if s.char_count() == s.len() {
                    i as i64
                } else {
                    super::text_substring::cp_len(&s[..i])
                })
            })),
        _ => Err("String.indexOf expects (string, string)".into()),
    }
}
/// `lastIndexOf(string, string) -> int?` — the codepoint offset of the **last** occurrence of `needle`,
/// else `null` (PHP `strrpos`, mapped from `false`). An empty needle is the codepoint length (PHP 8 +
/// Rust `rfind` agree). The `int?` complement of `indexOf`.
pub(super) fn text_last_index_of(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(needle)] => Ok(s
            .rfind(needle.as_str()) // DEC-677: a codepoint offset (bytes when ASCII)
            .map_or(Value::Null, |i| {
                Value::Int(if s.char_count() == s.len() {
                    i as i64
                } else {
                    super::text_substring::cp_len(&s[..i])
                })
            })),
        _ => Err("String.lastIndexOf expects (string, string)".into()),
    }
}
/// `removePrefix(string, string) -> string` — drop a leading `prefix` if present, else return `s`
/// unchanged (Kotlin/Swift ergonomics; PHP `str_starts_with` + `substr`). An empty prefix is a no-op.
pub(super) fn text_remove_prefix(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(pre)] => match s.strip_prefix(pre.as_str()) {
            Some(rest) => alloc::text(rest),
            None => Ok(Value::Str(s.clone())),
        },
        _ => Err("String.removePrefix expects (string, string)".into()),
    }
}
/// `removeSuffix(string, string) -> string` — drop a trailing `suffix` if present, else return `s`
/// unchanged (PHP `str_ends_with` + `substr`). An empty suffix is a no-op.
pub(super) fn text_remove_suffix(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(suf)] => match s.strip_suffix(suf.as_str()) {
            Some(rest) => alloc::text(rest),
            None => Ok(Value::Str(s.clone())),
        },
        _ => Err("String.removeSuffix expects (string, string)".into()),
    }
}
/// The float grammar (M4 `parseFloat`): `[+-]? digits? (. digits?)? ([eE][+-]?digits)?` with the
/// **strict**/**permissive** difference being only the leading/trailing dot. STRICT requires leading
/// integer digits and (if a dot is present) trailing fractional digits — `1`, `1.5`, `-2.5e3` ok;
/// `.5`, `5.` rejected. PERMISSIVE additionally accepts a lone leading or trailing dot (`.5`, `5.`),
/// requiring only one digit overall. **Both reject `inf`/`nan`** (the grammar requires digits, so
/// those non-numeric words never match) — this is what keeps `parseFloat` byte-identical with PHP,
/// whose `(float)` cast can't produce inf/nan and whose rendering would otherwise diverge.
pub(super) fn valid_float(s: &str, permissive: bool) -> bool {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0;
    if i < n && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < n && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut had_dot = false;
    let mut frac_digits = 0;
    if i < n && b[i] == b'.' {
        had_dot = true;
        i += 1;
        let f0 = i;
        while i < n && b[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - f0;
    }
    if permissive {
        if int_digits == 0 && frac_digits == 0 {
            return false; // a lone `.` (or `+`/`-`) is not a number
        }
    } else {
        if int_digits == 0 || (had_dot && frac_digits == 0) {
            return false; // strict: digits before, and after any dot
        }
    }
    if i < n && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < n && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let e0 = i;
        while i < n && b[i].is_ascii_digit() {
            i += 1;
        }
        if i - e0 == 0 {
            return false; // exponent marker with no digits
        }
    }
    i == n // every byte consumed
}
/// `parseFloat(string, bool permissive = false) -> float?` — parse a base-10 float, or `None` when the
/// string fails the grammar (see [`valid_float`]). Rust's `f64::from_str` is the value source of truth
/// (run on the validator-accepted slice); the gated PHP helper `__phorj_parse_float` mirrors the
/// grammar + cast. The `permissive` flag has a default of `false` (M4 default parameters), so
/// `parseFloat(s)` is strict and `parseFloat(s, true)` is lax.
pub(super) fn text_parse_float(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Bool(permissive)] => {
            if valid_float(s, *permissive) {
                Ok(s.parse::<f64>().map_or(Value::Null, Value::Float))
            } else {
                Ok(Value::Null)
            }
        }
        _ => Err("String.parseFloat expects (string, bool)".into()),
    }
}

/// The `Core.String` registry entries (M3 Track B Wave 2). NOTE the PHP arg order: `explode`/`implode`
/// take the separator first, and `str_replace` is `(search, replace, subject)` — the `php` closures
/// reorder accordingly so the erasure matches Phorj's `(subject, …)` argument order.
pub(super) fn text_is_empty(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::Bool(s.is_empty())),
        _ => Err("String.isEmpty expects (string)".into()),
    }
}

pub(super) fn text_trim_start(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => alloc::text(s.trim_start()),
        _ => Err("String.trimStart expects (string)".into()),
    }
}

pub(super) fn text_trim_end(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => alloc::text(s.trim_end()),
        _ => Err("String.trimEnd expects (string)".into()),
    }
}

/// `Text.count(string, string) -> int` — non-overlapping occurrences of the substring (PHP
/// `substr_count`). An empty needle is a clean fault (PHP `substr_count` rejects it too).
pub(super) fn text_count(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Str(sub)] => {
            if sub.is_empty() {
                return Err("String.count: the substring must not be empty".into());
            }
            Ok(Value::Int(
                i64::try_from(s.matches(sub.as_str()).count()).unwrap_or(i64::MAX),
            ))
        }
        _ => Err("String.count expects (string, string)".into()),
    }
}
