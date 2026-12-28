//! Where a PHP file names a class, a function or a constant, read from its tokens. A draft has only the last word of a
//! path, so what each name means is asked here, of the text, and not of the tree the parser builds.

use super::ast::{PhpName, PhpNameKind};
use super::lexer::{PTok, PTokenSpanned};
use super::words::{RESERVED, TYPES};

/// A name in the tokens: where it starts, its words, and what it stands for.
pub(super) struct Found {
    pub(super) at: usize,
    pub(super) segs: Vec<String>,
    pub(super) rooted: bool,
    pub(super) kind: PhpNameKind,
}

/// Every name of the file, those inside the holes of its strings included.
pub(super) fn of(toks: &[PTokenSpanned]) -> Vec<PhpName> {
    let named = |f: Found, line: usize| PhpName {
        segs: f.segs,
        rooted: f.rooted,
        kind: f.kind,
        line,
    };
    let mut out: Vec<PhpName> = scan(toks)
        .into_iter()
        .map(|f| {
            let line = toks[f.at].line;
            named(f, line)
        })
        .collect();
    for t in toks {
        let PTok::InterpStr(raw) = &t.tok else {
            continue;
        };
        for hole in holes(raw) {
            // The parser has read it, so it lexes, and it is not nested deeper than a parser goes.
            if let Ok(inner) = super::lexer::lex_php(&format!("<?php {hole}")) {
                out.extend(
                    of(&inner)
                        .into_iter()
                        .map(|n| PhpName { line: t.line, ..n }),
                );
            }
        }
    }
    out
}

/// The text of each `{$…}` of a string.
fn holes(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < chars.len() {
        let hole = chars[i] == '{' && chars.get(i + 1) == Some(&'$');
        match hole.then(|| super::parser::interp::scan_braced(&chars[i..])) {
            Some(Ok((inner, read))) => {
                out.push(inner);
                i += read;
            }
            _ => i += 1 + usize::from(chars[i] == '\\'),
        }
    }
    out
}

/// The names outside strings. Words of the language, PHP's own types, attributes, imports, what a declaration calls
/// itself and a constant without a path are left out.
pub(super) fn scan(toks: &[PTokenSpanned]) -> Vec<Found> {
    let t = Toks(toks);
    let mut out = Vec::new();
    let mut in_list = false; // after `implements` or an interface's `extends`: names and commas
    let mut attribute: Option<usize> = None; // the brackets open inside `#[…]`
    let mut i = 0;
    while i < toks.len() {
        match &toks[i].tok {
            PTok::AttrOpen => attribute = Some(0),
            PTok::LParen | PTok::LBracket => attribute = attribute.map(|d| d + 1),
            PTok::RParen | PTok::RBracket => attribute = attribute.and_then(|d| d.checked_sub(1)),
            _ => {}
        }
        let Some((segs, last)) = t.path(i) else {
            in_list &= matches!(toks[i].tok, PTok::Comma);
            i += 1;
            continue;
        };
        let rooted = toks[i].tok == PTok::Backslash;
        let word = (segs.len() == 1 && !rooted).then(|| segs[0].as_str());
        if t.is_member(i) || (word.is_some() && t.is_declared(i)) {
            i = last + 1;
            continue;
        }
        if let Some(w) = word.filter(|w| RESERVED.contains(w)) {
            in_list = matches!(w, "extends" | "implements") && t.is_keyword(i);
            // Not `f(use: …)`, an argument of that name.
            let import = matches!(w, "use" | "namespace")
                && t.is_keyword(i)
                && !t.is(i.wrapping_sub(1), &PTok::RParen);
            i += 1;
            while import
                && !matches!(
                    t.0.get(i).map(|x| &x.tok),
                    None | Some(PTok::Semi | PTok::LBrace)
                )
            {
                i += 1;
            }
            continue;
        }
        let of_attribute =
            attribute == Some(0) && (t.is(i - 1, &PTok::AttrOpen) || t.is(i - 1, &PTok::Comma));
        let kind = if t.is(last + 1, &PTok::LParen) && !t.word(i.wrapping_sub(1), &["new"]) {
            Some(PhpNameKind::Function)
        } else if in_list || t.is_class(i, last) {
            word.is_none_or(|w| !TYPES.contains(&w))
                .then_some(PhpNameKind::Class)
        } else {
            word.is_none().then_some(PhpNameKind::Constant)
        };
        if let Some(kind) = kind.filter(|_| !of_attribute) {
            out.push(Found {
                at: i,
                segs,
                rooted,
                kind,
            });
        }
        i = last + 1;
    }
    out
}

struct Toks<'a>(&'a [PTokenSpanned]);

impl Toks<'_> {
    fn is(&self, i: usize, t: &PTok) -> bool {
        self.0.get(i).map(|x| &x.tok) == Some(t)
    }

    fn word(&self, i: usize, any: &[&str]) -> bool {
        matches!(self.0.get(i).map(|x| &x.tok), Some(PTok::Ident(w)) if any.contains(&w.as_str()))
    }

    /// The path that starts at `i`, and its last place.
    fn path(&self, i: usize) -> Option<(Vec<String>, usize)> {
        let mut at = i + usize::from(self.is(i, &PTok::Backslash));
        let mut segs = Vec::new();
        while let Some(PTok::Ident(w)) = self.0.get(at).map(|x| &x.tok) {
            segs.push(w.clone());
            // `new \A`: a word of the language starts no path.
            if at == i && RESERVED.contains(&w.as_str()) {
                return Some((segs, at));
            }
            let more = self.is(at + 1, &PTok::Backslash)
                && matches!(self.0.get(at + 2).map(|x| &x.tok), Some(PTok::Ident(_)));
            if !more {
                return Some((segs, at));
            }
            at += 2;
        }
        None
    }

    fn is_member(&self, i: usize) -> bool {
        let before = i.checked_sub(1).map(|j| &self.0[j].tok);
        matches!(
            before,
            Some(PTok::Arrow | PTok::NullArrow | PTok::DoubleColon)
        )
    }

    /// Whether the word at `i` is the name a declaration gives.
    fn is_declared(&self, i: usize) -> bool {
        let by = i.wrapping_sub(1);
        if self.is(by, &PTok::Amp) {
            return self.word(by.wrapping_sub(1), &["function"]);
        }
        match self.0.get(by).map(|x| &x.tok) {
            Some(PTok::Ident(w)) => match w.as_str() {
                "function" | "class" | "interface" | "trait" | "enum" => !self.is_member(by),
                // `const Money OF = …` has a type; `case Money::A:` tests a value.
                "const" => !matches!(self.0.get(i + 1).map(|x| &x.tok), Some(PTok::Ident(_))),
                "case" => self.is(i + 1, &PTok::Semi) || self.is(i + 1, &PTok::Assign),
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether the word at `i` is the keyword it looks like: PHP also lets a member, a method or a constant have
    /// its name.
    fn is_keyword(&self, i: usize) -> bool {
        let named = self.is_member(i)
            || self.is(i.wrapping_sub(1), &PTok::Backslash)
            || self.word(i.wrapping_sub(1), &["function", "const", "case"]);
        let next = self.0.get(i + 1).map(|x| &x.tok);
        !named && matches!(next, Some(PTok::Ident(_) | PTok::Backslash))
    }

    /// Whether only a class, or a type of PHP's own, can have the name from `i` to `last`.
    fn is_class(&self, i: usize, last: usize) -> bool {
        let before = i.wrapping_sub(1);
        if self.word(before, &["new", "instanceof"]) && !self.is_member(before) {
            return true;
        }
        let typed_const = self.word(before, &["const"]);
        if typed_const || self.is(last + 1, &PTok::DoubleColon) {
            return true;
        }
        // `A|B $x`, `A ...$xs`
        let mut end = last + 1;
        while let Some((_, member)) = self
            .is(end, &PTok::Bar)
            .then(|| self.path(end + 1))
            .flatten()
        {
            end = member + 1;
        }
        end += usize::from(self.is(end, &PTok::Ellipsis));
        if matches!(self.0.get(end).map(|x| &x.tok), Some(PTok::Var(_))) {
            return true;
        }
        let first = self.first_of_union(i);
        let caught = self.is(first.wrapping_sub(1), &PTok::LParen)
            && self.word(first.wrapping_sub(2), &["catch"])
            && !self.is_member(first.wrapping_sub(2));
        caught || self.is_return_type(first)
    }

    /// Where the `A|B|C` starts whose member is at `i`.
    fn first_of_union(&self, mut i: usize) -> usize {
        while i >= 2 && self.is(i - 1, &PTok::Bar) {
            let mut start = i - 2;
            if !matches!(self.0[start].tok, PTok::Ident(_)) {
                return i;
            }
            while start >= 1 && self.is(start - 1, &PTok::Backslash) {
                start -= 1;
                if start >= 1 && matches!(self.0[start - 1].tok, PTok::Ident(_)) {
                    start -= 1;
                }
            }
            i = start;
        }
        i
    }

    /// Whether what starts at `i` stands after the `:` of a function's header, and not after the one of a `?:`.
    fn is_return_type(&self, i: usize) -> bool {
        let Some(mut j) = i.checked_sub(1) else {
            return false;
        };
        if self.is(j, &PTok::Question) && j > 0 {
            j -= 1;
        }
        if !self.is(j, &PTok::Colon) || j == 0 || !self.is(j - 1, &PTok::RParen) {
            return false;
        }
        let (mut open, mut depth) = (j - 1, 1);
        while depth > 0 && open > 0 {
            open -= 1;
            depth +=
                i32::from(self.is(open, &PTok::RParen)) - i32::from(self.is(open, &PTok::LParen));
        }
        let Some(head) = open.checked_sub(1).filter(|_| depth == 0) else {
            return false;
        };
        // `function (`, `fn (`, `) use (`, `function name (`; a method may have any of these names.
        (self.word(head, &["function", "fn"]) && !self.is_member(head))
            || (self.word(head, &["use"]) && head > 0 && self.is(head - 1, &PTok::RParen))
            || (head > 0 && self.word(head - 1, &["function"]) && !self.is_member(head - 1))
    }
}
