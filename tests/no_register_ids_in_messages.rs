//! DEC-617 (2): no user-facing text cites a decision-register id.
//!
//! A diagnostic, hint, runtime fault, `phg explain` entry, help page, lift refusal or emitted PHP
//! line that says `(DEC-331)` points a user at a register they cannot see. This test lexes every
//! non-test source file under `src/`, collects its string literals (comments and char literals
//! skipped, raw strings and `\`-continued strings included) and fails on any literal that holds
//! `DEC-<digits>`, except:
//! - a literal that is the message of an internal invariant (`unreachable!`, `panic!`, an
//!   `assert*!` or `.expect(`): it reports a compiler bug, not a user mistake;
//! - a comment line inside an embedded Phorj prelude (`*prelude*.rs`): prelude comments are
//!   never printed. Comments inside EMITTED PHP are printed (they land in `phg transpile`
//!   output), so they are not exempt.

use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "tests") {
                continue;
            }
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if name == "tests.rs" || name.contains("_tests") {
                continue;
            }
            out.push(p);
        }
    }
}

/// `(byte offset, contents)` of every string literal in `src`.
fn literals(src: &str) -> Vec<(usize, String)> {
    let b = src.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0;
    let ident = |k: usize| k > 0 && (b[k - 1].is_ascii_alphanumeric() || b[k - 1] == b'_');
    while i < n {
        if b[i..].starts_with(b"//") {
            i = b[i..].iter().position(|&c| c == b'\n').map_or(n, |j| i + j);
        } else if b[i..].starts_with(b"/*") {
            let mut depth = 1;
            i += 2;
            while i < n && depth > 0 {
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if (b[i] == b'r' || (b[i] == b'b' && i + 1 < n && b[i + 1] == b'r')) && !ident(i) {
            let start = if b[i] == b'b' { i + 2 } else { i + 1 };
            let hashes = b[start..].iter().take_while(|&&c| c == b'#').count();
            if start + hashes < n && b[start + hashes] == b'"' {
                let body = start + hashes + 1;
                let close = format!("\"{}", "#".repeat(hashes));
                let end = body + src[body..].find(&close).expect("unterminated raw string");
                out.push((i, src[body..end].to_string()));
                i = end + close.len();
            } else {
                i += 1;
            }
        } else if b[i] == b'"' {
            let mut j = i + 1;
            while b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            out.push((i, src[i + 1..j].to_string()));
            i = j + 1;
        } else if b[i] == b'\'' {
            // a char literal ('"', '\'', '\u{..}') or a lifetime ('a): skip just the quoted char
            // (a quote is ASCII, so `i + 1` is a char boundary)
            let rest = &src[i + 1..];
            let skip = if let Some(r) = rest.strip_prefix('\\') {
                r[1..].find('\'').map_or(1, |k| k + 4)
            } else {
                let mut cs = rest.char_indices();
                match (cs.next(), cs.next()) {
                    (Some(_), Some((k, '\''))) => k + 2,
                    _ => 1,
                }
            };
            i += skip;
        } else {
            i += 1;
        }
    }
    out
}

fn has_register_id(s: &str) -> bool {
    s.match_indices("DEC-").any(|(k, _)| {
        s[k + 4..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    })
}

/// The code leading up to a literal is an internal-invariant macro still open (no `;`/`{`/`}`
/// since its opening parenthesis).
fn is_internal(src: &str, off: usize) -> bool {
    let mut from = off.saturating_sub(400);
    while !src.is_char_boundary(from) {
        from += 1;
    }
    let lead = &src[from..off];
    [
        "unreachable!",
        "panic!",
        "assert!",
        "assert_eq!",
        "assert_ne!",
        ".expect(",
    ]
    .iter()
    .filter_map(|m| lead.rfind(m).map(|k| &lead[k..]))
    .any(|tail| !tail.contains([';', '{', '}']))
}

#[test]
fn no_user_facing_text_cites_a_register_id() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    assert!(
        files.len() > 300,
        "the scan must see the source tree: {}",
        files.len()
    );
    let mut hits = Vec::new();
    for p in &files {
        let src = fs::read_to_string(p).unwrap();
        let rel = p.strip_prefix(root).unwrap().display().to_string();
        let prelude = rel.contains("prelude");
        for (off, text) in literals(&src) {
            if !has_register_id(&text) || is_internal(&src, off) {
                continue;
            }
            let printed = text
                .lines()
                .filter(|l| !(prelude && l.trim_start().starts_with("//")))
                .any(has_register_id);
            if printed {
                let line = src[..off].matches('\n').count() + 1;
                hits.push(format!("{rel}:{line}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "{} user-facing literal(s) cite a register id (DEC-617: point at a `phg explain` code \
         or say the rule in words instead):\n{}",
        hits.len(),
        hits.join("\n")
    );
}

#[test]
fn the_scanner_finds_what_it_must() {
    let src = r##"
        // DEC-1 in a comment
        /* DEC-2 */
        let c = '"';
        let a = "plain (DEC-3)";
        let r = r#"raw DEC-4"#;
        let m = format!("x \
            DEC-5");
        unreachable!("internal DEC-6");
        let z = "DEC-x not an id";
    "##;
    let found: Vec<String> = literals(src)
        .into_iter()
        .filter(|(o, t)| has_register_id(t) && !is_internal(src, *o))
        .map(|(_, t)| t)
        .collect();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].contains("DEC-3") && found[1].contains("DEC-4") && found[2].contains("DEC-5"));
}
