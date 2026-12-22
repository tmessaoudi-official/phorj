//! The reject scans behind `Core.Regex` (DEC-461; round-4 panel R1–R7 / F1–F3), split out of
//! `engine.rs` (Invariant 13). Two scans, each ported VERBATIM to PHP in
//! `transpile/runtime_php_regex.rs` (`__phorj_regex_pcre_divergent`, `__phorj_regex_linear_unsupported`)
//! so a DYNAMIC pattern is refused identically on every leg; a LITERAL pattern is refused at check
//! time by `checker/calls/regex.rs` through the same functions.
//!
//! * [`pcre_divergent`] — applies to BOTH engines. Syntax the `regex` crate (and `fancy-regex`, which
//!   delegates the regular subset to it) reads DIFFERENTLY from PCRE, or that only one side accepts:
//!   class-set operators and nested classes (`[a-z&&[^aeiou]]`, `[[ab]]` — PCRE reads the brackets as
//!   characters), POSIX classes (`[[:alpha:]]` — ASCII to the crate, Unicode under PCRE's UCP), `\v`/`\V`
//!   (a vertical-tab LITERAL to the crate, a whitespace CLASS under PCRE), `\h`/`\H` (a hex digit to
//!   `fancy-regex`, horizontal whitespace under PCRE — audit F7, 2026-10-06), the crate-only `\<` `\>`
//!   `\b{…}` boundaries, the inline `u`/`R` flags, and the PCRE-only constructs neither crate implements
//!   (`\Q…\E`, `(?#…)`, `(?|…)`, `(?'n'…)`, `(?P=n)`, `(?P>n)`, `(?C…)`, `\X`, `\N`, `\0`, `\e`, `\c`),
//!   every `\g` form (`\g1`, `\g{1}`: a group call or an error natively, a back-reference under PCRE) and `{,}` (`*` to
//!   `fancy-regex`, literal text under PCRE), a condition that is no group's number or bracketed name
//!   (`(?(name)…)` is text to match to `fancy-regex`, a group test under PCRE), `\k<1>`,
//!   plus the two Oniguruma-isms `fancy-regex` added and PCRE refuses (`\O` since 0.15, `(?~…)` since 0.18),
//!   and the brace quantifiers PCRE2 10.43 re-read (`{,n}` and spaces inside `{n,m}` — literal text on
//!   10.42, so the PHP leg's meaning depends on the host's PCRE2 build; DEC-522).
//!   Every one of these was accepted by both legs with a DIFFERENT meaning, or faulted natively while
//!   PHP ran it, with every leg exiting 0 — the Invariant-14 case-3 shape.
//! * [`linear_unsupported`] — applies to the LINEAR engine only: PCRE's backtracking-only syntax that
//!   `Regex.compileBacktracking` exists for.
//!
//! What the scans are NOT: the `regex` crate's grammar. A dynamic pattern using some further construct
//! the crate refuses and PCRE accepts still faults natively and runs under PHP — disclosed in
//! KNOWN_ISSUES §Core.Regex. Literal patterns have no such gap (the crate itself validates them at
//! check time on every leg).

/// Why a pattern is refused, for the checker's code choice and hint.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RejectKind {
    /// PCRE-class syntax the linear engine omits; `compileBacktracking` accepts it.
    LinearOnly,
    /// The native engines and PCRE disagree on it; no constructor makes it byte-identical.
    NotPortable,
    /// The pattern does not parse on the engine that would compile it.
    Invalid,
}

/// Why BOTH engines refuse `pattern`, if they do (see the module doc). Escape- and class-aware.
pub fn pcre_divergent(pattern: &str) -> Option<&'static str> {
    let b = pattern.as_bytes();
    let mut i = 0;
    let mut in_class = false;
    // DEC-589 (a): the group names seen so far; a second `(?<n>…)`/`(?P<n>…)` is refused, because PCRE
    // refuses a duplicate name unless `(?J)` is set, while the native engines accept it.
    let mut names: Vec<&[u8]> = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            let Some(&n) = b.get(i + 1) else { break };
            match n {
                b'v' | b'V' => {
                    return Some(
                        "the `\\v`/`\\V` escape (a vertical-tab literal to the native engines, a \
                         whitespace class under PCRE)",
                    )
                }
                b'h' | b'H' => {
                    return Some(
                        "the `\\h`/`\\H` escape (a hex digit to `fancy-regex`, horizontal \
                         whitespace under PCRE)",
                    )
                }
                b'Q' | b'E' => return Some("`\\Q…\\E` quoting (PCRE-only)"),
                b'X' | b'N' | b'e' | b'c' | b'0' => {
                    return Some("a PCRE-only escape (`\\X`, `\\N`, `\\e`, `\\c`, `\\0`)")
                }
                b'O' => {
                    return Some(
                        "the `\\O` escape (any character to `fancy-regex`, an unknown escape under PCRE)",
                    )
                }
                b'<' | b'>' if !in_class => {
                    return Some("the `\\<`/`\\>` word boundaries (literal `<`/`>` under PCRE)")
                }
                b'b' if !in_class && b.get(i + 2) == Some(&b'{') => {
                    return Some("a `\\b{…}` boundary assertion (crate-only)")
                }
                b'g' => {
                    return Some(
                        "a `\\g` group call or back-reference (the engines read it differently; write the \
                         group's pattern again, or `\\1`/`\\k<name>` for what it matched)",
                    )
                }
                b'k' if matches!(b.get(i + 2), Some(b'<' | b'\''))
                    && matches!(b.get(i + 3), Some(b'0'..=b'9' | b'-' | b'+')) =>
                {
                    return Some(
                        "a numbered `\\k<1>` back-reference (`\\k` takes a name under PCRE; write `\\1`)",
                    )
                }
                _ => {}
            }
            // The braces after `\x` `\o` `\p` `\P` `\k` are the escape's argument, not a quantifier.
            if matches!(n, b'x' | b'o' | b'p' | b'P' | b'k') && b.get(i + 2) == Some(&b'{') {
                if let Some(close) = b[i + 2..].iter().position(|&x| x == b'}') {
                    i += 2 + close + 1;
                    continue;
                }
            }
            i += 2;
            continue;
        }
        if in_class {
            match c {
                b']' => in_class = false,
                b'[' => {
                    return Some(if b.get(i + 1) == Some(&b':') {
                        "a POSIX class (`[[:alpha:]]` — ASCII to the native engines, Unicode under \
                         PCRE's UCP; write `\\p{…}` or an explicit range)"
                    } else {
                        "a nested character class (PCRE reads the inner brackets as characters)"
                    });
                }
                b'&' | b'-' | b'~' if b.get(i + 1) == Some(&c) => {
                    return Some(
                        "a class-set operator (`&&`, `--`, `~~` — PCRE reads them as characters)",
                    )
                }
                _ => {}
            }
            i += 1;
            continue;
        }
        match c {
            b'[' => {
                in_class = true;
                i += 1;
                if b.get(i) == Some(&b'^') {
                    i += 1;
                }
                if b.get(i) == Some(&b']') {
                    i += 1;
                }
                continue;
            }
            b'(' if b.get(i + 1) == Some(&b'?') => {
                let name_at = match (b.get(i + 2), b.get(i + 3)) {
                    (Some(b'<'), Some(n)) if *n != b'=' && *n != b'!' => Some(i + 3),
                    (Some(b'P'), Some(b'<')) => Some(i + 4),
                    _ => None,
                };
                if let Some(s) = name_at {
                    let e = b[s..].iter().position(|&x| x == b'>').map_or(b.len(), |p| s + p);
                    let name = &b[s..e];
                    let word = |x: &u8| x.is_ascii_alphanumeric() || *x == b'_' || *x >= 0x80;
                    if name.first().is_some_and(u8::is_ascii_digit)
                        || !name.iter().all(word)
                        || name.len() > 128
                    {
                        return Some(
                            "a group name PCRE refuses (start it with a letter or `_`, use only \
                             letters, digits and `_`, at most 128 bytes)",
                        );
                    }
                    if names.contains(&&b[s..e]) {
                        return Some(
                            "a group name used twice (PCRE refuses a duplicate name; give each group \
                             its own name)",
                        );
                    }
                    names.push(&b[s..e]);
                }
                match (b.get(i + 2), b.get(i + 3)) {
                    (Some(b'('), _) if !names_a_group(&b[i + 3..]) => {
                        return Some(
                            "a condition that is not a group, as in `(?(name)…)` (text to match for the \
                             native engines; PCRE reads a group's name, or refuses it; write \
                             `(?(1)…)` or `(?(<name>)…)`)",
                        )
                    }
                    (Some(b'#'), _) => return Some("a `(?#…)` comment (PCRE-only)"),
                    (Some(b'|'), _) => return Some("a `(?|…)` branch-reset group (PCRE-only)"),
                    (Some(b'\''), _) => return Some("a `(?'name'…)` group (PCRE-only spelling)"),
                    (Some(b'P'), Some(b'=')) => {
                        return Some("a `(?P=name)` back-reference (PCRE-only spelling)")
                    }
                    (Some(b'P'), Some(b'>')) => return Some("a `(?P>name)` recursion (PCRE-only)"),
                    (Some(b'&'), _) => return Some("a `(?&name)` recursion (PCRE-only)"),
                    (Some(b'C'), _) => return Some("a `(?C…)` callout (PCRE-only)"),
                    (Some(b'~'), _) => return Some(
                        "a `(?~…)` absent operator (Oniguruma syntax `fancy-regex` accepts; PCRE \
                             refuses it)",
                    ),
                    _ => {}
                }
                // An inline flag group: letters (and `-`) up to `)` or `:`.
                let mut j = i + 2;
                while j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'-') {
                    if b[j] == b'u' {
                        return Some(
                            "the inline `u` flag (the native engines are always Unicode; PCRE \
                             refuses `(?u)`/`(?-u)`)",
                        );
                    }
                    if b[j] == b'R' {
                        return Some(
                            "the inline `R` flag (CRLF mode to the native engines, recursion \
                             under PCRE)",
                        );
                    }
                    j += 1;
                }
            }
            b'{' if b[i + 1..].starts_with(b",}") => {
                return Some(
                    "a `{,}` quantifier (any number of times to `fancy-regex`, literal text under PCRE; \
                     write `*` or `\\{,\\}`)",
                )
            }
            b'{' if brace_quantifier_is_version_dependent(&b[i + 1..]) => {
                return Some(
                    "a `{,n}` quantifier or spaces inside a `{n,m}` quantifier (PCRE2 reads them as \
                     a quantifier only from 10.43 and as literal text before, so the PHP leg depends \
                     on the host's PCRE2 build; write `{0,n}` and drop the spaces)",
                )
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether the condition after `(?(` is a group's number, or its name in `<…>` or `'…'`. A look-around
/// passes too: the native engine refuses that one itself.
fn names_a_group(condition: &[u8]) -> bool {
    match (condition.first(), condition.get(1)) {
        (Some(b'<' | b'\''), next) => !matches!(next, Some(b'0'..=b'9' | b'-' | b'+')),
        (first, _) => matches!(first, None | Some(b'0'..=b'9' | b'-' | b'+' | b'?')),
    }
}

/// Whether the text after a top-level `{` is a counted repetition only from PCRE2 10.43 on (DEC-522):
/// `{,n}`, or a space/tab inside `{n}` `{n,}` `{n,m}`. PCRE2 10.42 reads both as literal text,
/// `fancy-regex` reads the first as a quantifier and the second as text, and the `regex` crate reads
/// both as quantifiers. Braces holding no digit (`{ }`, `{ , }`) are literal everywhere and pass; the
/// caller refuses `{,}` itself.
fn brace_quantifier_is_version_dependent(rest: &[u8]) -> bool {
    fn blanks(rest: &[u8], j: &mut usize) -> bool {
        let start = *j;
        while matches!(rest.get(*j), Some(b' ' | b'\t')) {
            *j += 1;
        }
        *j > start
    }
    fn digits(rest: &[u8], j: &mut usize) -> bool {
        let start = *j;
        while rest.get(*j).is_some_and(u8::is_ascii_digit) {
            *j += 1;
        }
        *j > start
    }
    let mut j = 0;
    let mut spaced = blanks(rest, &mut j);
    let min = digits(rest, &mut j);
    spaced |= blanks(rest, &mut j);
    let comma = rest.get(j) == Some(&b',');
    let mut max = false;
    if comma {
        j += 1;
        spaced |= blanks(rest, &mut j);
        max = digits(rest, &mut j);
        spaced |= blanks(rest, &mut j);
    }
    rest.get(j) == Some(&b'}') && (min || max) && (spaced || (comma && !min))
}

/// Why the LINEAR engine refuses `pattern`, if it does. Escape- and character-class-aware, so `\+`
/// and `[+]+` are ordinary. Names the construct so the diagnostic can point at `compileBacktracking`.
pub fn linear_unsupported(pattern: &str) -> Option<&'static str> {
    let b = pattern.as_bytes();
    let mut i = 0;
    let mut in_class = false;
    // Whether the previous token was a quantifier (`*`, `+`, `?`, `{n,m}`), so a following `+` is
    // possessive rather than a second quantifier the crate would nest.
    let mut after_quantifier = false;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            let Some(&n) = b.get(i + 1) else { break };
            if !in_class {
                match n {
                    b'1'..=b'9' | b'g' | b'k' => return Some("a back-reference"),
                    b'R' | b'Z' | b'G' | b'K' => {
                        return Some("a PCRE-only escape (`\\R`, `\\Z`, `\\G`, `\\K`)")
                    }
                    _ => {}
                }
            }
            i += 2;
            after_quantifier = false;
            continue;
        }
        if in_class {
            if c == b']' {
                in_class = false;
            }
            i += 1;
            continue;
        }
        match c {
            b'[' => {
                in_class = true;
                // A leading `]` (or `^]`) is literal inside a class.
                i += 1;
                if b.get(i) == Some(&b'^') {
                    i += 1;
                }
                if b.get(i) == Some(&b']') {
                    i += 1;
                }
                after_quantifier = false;
                continue;
            }
            b'(' => {
                if b.get(i + 1) == Some(&b'*') {
                    return Some("a PCRE verb `(*…)`");
                }
                if b.get(i + 1) == Some(&b'?') {
                    match (b.get(i + 2), b.get(i + 3)) {
                        (Some(b'='), _) | (Some(b'!'), _) => return Some("look-ahead"),
                        (Some(b'<'), Some(b'=')) | (Some(b'<'), Some(b'!')) => {
                            return Some("look-behind")
                        }
                        (Some(b'>'), _) => return Some("an atomic group"),
                        (Some(b'('), _) => return Some("a conditional group"),
                        (Some(b'R'), _) | (Some(b'0'..=b'9'), _) | (Some(b'&'), _) => {
                            return Some("a recursive group")
                        }
                        _ => {}
                    }
                }
                after_quantifier = false;
            }
            b'{' => {
                if b.get(i + 1) == Some(&b',') {
                    return Some("a `{,n}` quantifier");
                }
                // A `{n}`/`{n,m}` bound counts as a quantifier for the possessive check below.
                if let Some(close) = b[i..].iter().position(|&x| x == b'}') {
                    let inner = &b[i + 1..i + close];
                    if !inner.is_empty() && inner.iter().all(|x| x.is_ascii_digit() || *x == b',') {
                        i += close + 1;
                        after_quantifier = true;
                        continue;
                    }
                }
                after_quantifier = false;
            }
            b'*' | b'+' | b'?' => {
                if after_quantifier && c == b'+' {
                    return Some("a possessive quantifier");
                }
                // `??`, `*?`, `+?` are lazy (supported); `?` after a quantifier keeps the flag off.
                after_quantifier = c != b'?' || !after_quantifier;
                i += 1;
                continue;
            }
            _ => after_quantifier = false,
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_syntax_passes_both_scans() {
        for p in [
            r"[a-z]+",
            r"[^\]]",
            r"\p{L}+",
            r"[\[\]]",
            r"x{2,3}",
            r"(?i)a",
            r"(?P<n>a)b",
            r"\bword\b",
            r"[a-]",
            r"a\{b",
            r"(?<y>\d{4})-(?<m>\d{2})",
            r"[+]+",
            r"\+",
        ] {
            assert_eq!(pcre_divergent(p), None, "{p}");
            assert_eq!(linear_unsupported(p), None, "{p}");
        }
    }

    #[test]
    fn divergent_syntax_is_named() {
        for p in [
            r"[[ab]]",
            r"[a-z&&[^aeiou]]",
            r"[a-z--b]",
            r"[a~~b]",
            r"[[:alpha:]]",
            r"a\v",
            r"\V",
            r"a\h",
            r"\Hx",
            r"[\h]",
            r"(?-u)\w",
            r"(?u)a",
            r"(?R)a",
            r"\<a",
            r"a\>",
            r"\b{start}",
            r"\Qa\E",
            r"(?#c)a",
            r"(?|a)",
            r"(?'n'a)",
            r"(?P=n)",
            r"(?P>n)",
            r"(?C)a",
            r"\X",
            r"\N",
            r"\0",
            r"\e",
            r"\cA",
            // fancy-regex 0.15 (`\O`) and 0.18 (`(?~…)`) began accepting these; PCRE still refuses them.
            r"a\Ob",
            r"(?~abc)",
            // PCRE2 10.43 made these quantifiers; 10.42 (CI's ubuntu-24.04) reads them as literal text.
            r"x{,2}y",
            r"x{ 2}y",
            r"x{2 }y",
            r"x{1 , 2}y",
            "x{\t2}y",
            r"x{ ,2}y",
            r"\d{ 2}",
            r"a\\{ 2}",
            // A quantifier to `fancy-regex`, literal text under PCRE.
            r"x{,}y",
            // PCRE back-references; `fancy-regex` calls the group for the first and refuses the others.
            r"(a|b)\g1",
            r"(a|b)\g{1}",
            r"(a|b)\g{-1}",
        ] {
            assert!(
                pcre_divergent(p).is_some(),
                "{p} must be rejected on both engines"
            );
        }
    }

    #[test]
    fn brace_forms_every_pcre2_reads_alike_are_not_divergent() {
        for p in [
            r"x{2}", r"x{2,}", r"x{2,3}", r"x{ }y", r"x{ , }y", r"x{2 3}y", r"[{ 2}]", r"a\{ 2}",
            r"\p{L}", r"\x{41}", r"\x{ 41}", r"\p{ L}", r"[x{,}]", r"x\{,}y",
        ] {
            assert_eq!(pcre_divergent(p), None, "{p}");
        }
    }

    #[test]
    fn linear_only_syntax_is_named() {
        for p in [
            r"a++",
            r"a(?=b)",
            r"(a)\1",
            r"a\R",
            r"a\Z",
            r"a{,3}b",
            r"(?>a)b",
            r"a*+",
            r"(?<=a)b",
            r"\k<n>",
            r"(*ACCEPT)a",
        ] {
            assert!(
                linear_unsupported(p).is_some(),
                "{p} must be linear-rejected"
            );
        }
    }
}
