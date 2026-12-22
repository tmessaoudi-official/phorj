//! The reject scan for repeats the native engines and PCRE read differently (REGEX-ANCHOR-QUANTIFIER,
//! REGEX-LAST-ITERATION-CAPTURE), the structural half of [`super::reject::pcre_divergent`]. Ported to
//! PHP in `transpile/runtime_php_regex_repeat.rs`, so a dynamic pattern is refused on every leg.
//!
//! * A quantifier on an anchor (`^*`, `\b?`) or on another quantifier (`a**`): PCRE refuses the pattern.
//! * A group repeated without an upper bound whose body can match the empty string. PCRE runs one last
//!   empty turn: a capture in the body then holds that turn's empty text (`(a?)+` on `aa` gives an
//!   empty group 1), where the native engines keep the turn before; and when the body prefers the empty
//!   match to another way (`(?:a??)+`, `(?:b?|c)*`) the two stop at different places. `(?:a*)*`, which
//!   takes the empty match last and captures nothing, reads the same and passes.
//! * A group repeated zero times (`(a){0}`): PCRE anchors the pattern on what the group holds, and
//!   `fancy-regex` reports its capture.
//! * `(a+?)*`, a repeated group whose whole body is one lazy unbounded repeat: `fancy-regex` stops
//!   after one turn, or gives the capture every turn's text.
//!
//! The rules come from generated patterns run on both engines, compared on the first match and its
//! captures.

const ANCHOR: &str = "a quantifier on an anchor (`^*`, `\\b?` — PCRE refuses the pattern; put the \
     anchor in a group or drop the quantifier)";
const QUANTIFIER: &str =
    "a quantifier on another quantifier (`a**`, `a{2}{3}` — PCRE refuses the pattern; put the first \
     one in a group)";
const EMPTY_CAPTURE: &str =
    "a repeated group that can match the empty string and holds a capture (`(a?)+` — the capture \
     keeps a different turn under PCRE; make each turn match at least one character)";
const EMPTY_FIRST: &str =
    "a repeated group that prefers the empty string to another match (`(?:a??)+`, `(?:b?|c)*` — the \
     repeat stops at a different place under PCRE; make each turn match at least one character)";
const ZERO_TIMES: &str = "a group repeated zero times (`(a){0}`; remove the group)";
const LAZY_BODY: &str = "a repeated group whose whole body is one lazy repeat (`(a+?)*` — \
     `fancy-regex` stops after one turn; write `(a)*`)";

/// What a repeat needs to know of the piece before it.
#[derive(Clone, Copy)]
struct Piece {
    kind: Kind,
    /// Can match the empty string.
    empty: bool,
    /// Can match it before it has tried every other way.
    empty_first: bool,
    captures: bool,
    /// One lazy unbounded repeat and nothing else, groups around it aside.
    lazy_only: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Atom,
    Group,
    Anchor,
    Quantified,
}

const ATOM: Piece = Piece {
    kind: Kind::Atom,
    empty: false,
    empty_first: false,
    captures: false,
    lazy_only: false,
};

/// An open group (or the whole pattern): its finished branches, then the branch being read.
struct Frame {
    capture: bool,
    look_around: bool,
    captures: bool,
    branches: usize,
    done_empty: bool,
    done_empty_first: bool,
    empty: bool,
    empty_first: bool,
    pieces: usize,
    lazy_only: bool,
}

impl Frame {
    fn new(capture: bool, look_around: bool) -> Frame {
        Frame {
            capture,
            look_around,
            captures: false,
            branches: 1,
            done_empty: false,
            done_empty_first: false,
            empty: true,
            empty_first: false,
            pieces: 0,
            lazy_only: false,
        }
    }

    fn add(&mut self, p: Piece) {
        self.empty &= p.empty;
        self.empty_first |= p.empty_first;
        self.captures |= p.captures;
        self.pieces += 1;
        self.lazy_only = p.lazy_only;
    }

    /// End a branch: an empty match in it is preferred to every branch after it.
    fn next_branch(&mut self) {
        self.done_empty |= self.empty;
        self.done_empty_first |= self.empty;
        self.branches += 1;
        self.empty = true;
        self.empty_first = false;
    }

    fn close(self) -> Piece {
        let empty = self.done_empty || self.empty;
        Piece {
            kind: Kind::Group,
            empty: empty || self.look_around,
            empty_first: !self.look_around
                && (self.done_empty_first || (self.empty && self.empty_first)),
            captures: self.captures || self.capture,
            lazy_only: self.branches == 1 && self.pieces == 1 && self.lazy_only,
        }
    }
}

/// The quantifier at `b[i..]`: its bounds and the place after it, a lazy or possessive mark left out.
fn quantifier(b: &[u8], i: usize) -> Option<(bool, bool, bool, usize)> {
    // (minimum is zero, unbounded, maximum is zero, end)
    match b[i] {
        b'*' => Some((true, true, false, i + 1)),
        b'+' => Some((false, true, false, i + 1)),
        b'?' => Some((true, false, false, i + 1)),
        b'{' => {
            let close = i + b[i..].iter().position(|&c| c == b'}')?;
            let text = &b[i + 1..close];
            let (min, max) = match text.iter().position(|&c| c == b',') {
                Some(comma) => (&text[..comma], Some(&text[comma + 1..])),
                None => (text, None),
            };
            let digits = |t: &[u8]| t.iter().all(u8::is_ascii_digit);
            if min.is_empty() || !digits(min) || !digits(max.unwrap_or(b"")) {
                return None;
            }
            let zero = |t: &[u8]| t.iter().all(|&c| c == b'0');
            match max {
                Some([]) => Some((zero(min), true, false, close + 1)),
                Some(m) => Some((zero(min), false, zero(m), close + 1)),
                None => Some((zero(min), false, zero(min), close + 1)),
            }
        }
        _ => None,
    }
}

/// The place after an escape at `b[i]` (a backslash), and the piece it is.
fn escape(b: &[u8], i: usize) -> (usize, Piece) {
    let Some(&x) = b.get(i + 1) else {
        return (i + 1, ATOM);
    };
    let mut j = i + 2;
    let argument = match (x, b.get(j)) {
        (b'x' | b'o' | b'p' | b'P' | b'g' | b'k', Some(b'{')) => Some(b'}'),
        (b'g' | b'k', Some(b'<')) => Some(b'>'),
        (b'g' | b'k', Some(b'\'')) => Some(b'\''),
        _ => None,
    };
    if let Some(end) = argument {
        if let Some(n) = b[j + 1..].iter().position(|&c| c == end) {
            j += n + 2;
        }
    }
    let piece = match x {
        b'b' | b'B' | b'A' | b'z' | b'Z' | b'G' | b'K' => Piece {
            kind: Kind::Anchor,
            empty: true,
            ..ATOM
        },
        // A back-reference or a group call may match the empty string.
        b'1'..=b'9' | b'g' | b'k' => {
            while x.is_ascii_digit() && b.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            Piece {
                empty: true,
                ..ATOM
            }
        }
        _ => ATOM,
    };
    (j, piece)
}

/// The place after a character class opened at `b[i]`.
fn class_end(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    if b.get(j) == Some(&b'^') {
        j += 1;
    }
    if b.get(j) == Some(&b']') {
        j += 1;
    }
    while j < b.len() && b[j] != b']' {
        j += if b[j] == b'\\' { 2 } else { 1 };
    }
    (j + 1).min(b.len())
}

/// What a `(` at `b[i]` opens: the group and the place its body starts, or no group for a bare flag
/// setting (`(?i)`). `Err` when the `x` flag makes blanks and `#` comments invisible.
fn open(b: &[u8], i: usize) -> Result<(Option<Frame>, usize), ()> {
    if b.get(i + 1) != Some(&b'?') {
        return Ok((Some(Frame::new(true, false)), i + 1));
    }
    let after = |from: usize, c: u8| {
        let n = b[from.min(b.len())..].iter().position(|&x| x == c);
        n.map_or(b.len(), |n| from + n + 1)
    };
    match (b.get(i + 2), b.get(i + 3)) {
        (Some(b'=' | b'!'), _) => Ok((Some(Frame::new(false, true)), i + 3)),
        (Some(b'<'), Some(b'=' | b'!')) => Ok((Some(Frame::new(false, true)), i + 4)),
        (Some(b'<'), _) | (Some(b'P'), Some(b'<')) => {
            Ok((Some(Frame::new(true, false)), after(i + 2, b'>')))
        }
        (Some(b'>'), _) => Ok((Some(Frame::new(false, false)), i + 3)),
        // A conditional group: its condition is not part of a branch.
        (Some(b'('), _) => Ok((Some(Frame::new(false, false)), after(i + 3, b')'))),
        _ => {
            let mut j = i + 2;
            while b
                .get(j)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'-')
            {
                if b[j] == b'x' {
                    return Err(());
                }
                j += 1;
            }
            let frame = (b.get(j) != Some(&b')')).then(|| Frame::new(false, false));
            Ok((frame, j + 1))
        }
    }
}

/// Why PCRE and the native engines read a repeat of `pattern` differently, if they do.
pub(super) fn repeat_divergent(pattern: &str) -> Option<&'static str> {
    let b = pattern.as_bytes();
    let mut open_groups = vec![Frame::new(false, false)];
    // The piece a quantifier would apply to, and the branch's state before it was added.
    let mut last: Option<Piece> = None;
    let mut before = (true, false);
    let mut i = 0;
    while i < b.len() {
        if let Some((min_zero, unbounded, max_zero, end)) = quantifier(b, i) {
            // Nothing to repeat: every engine refuses the pattern itself.
            let p = last?;
            match p.kind {
                Kind::Anchor => return Some(ANCHOR),
                Kind::Quantified => return Some(QUANTIFIER),
                Kind::Atom | Kind::Group => {}
            }
            let lazy = b.get(end) == Some(&b'?');
            i = end + usize::from(lazy || b.get(end) == Some(&b'+'));
            if unbounded && p.empty && p.captures {
                return Some(EMPTY_CAPTURE);
            }
            if unbounded && p.empty && p.empty_first {
                return Some(EMPTY_FIRST);
            }
            if max_zero && p.kind == Kind::Group {
                return Some(ZERO_TIMES);
            }
            if unbounded && min_zero && p.captures && p.lazy_only {
                return Some(LAZY_BODY);
            }
            let empty = p.empty || min_zero;
            let repeated = Piece {
                kind: Kind::Quantified,
                empty,
                empty_first: empty && (p.empty_first || lazy),
                captures: p.captures,
                lazy_only: lazy && unbounded,
            };
            let top = open_groups.last_mut()?;
            (top.empty, top.empty_first) = before;
            top.pieces -= 1;
            top.add(repeated);
            last = Some(repeated);
            continue;
        }
        let piece = match b[i] {
            b'\\' => {
                let (end, piece) = escape(b, i);
                i = end;
                piece
            }
            b'[' => {
                i = class_end(b, i);
                ATOM
            }
            b'^' | b'$' => {
                i += 1;
                Piece {
                    kind: Kind::Anchor,
                    empty: true,
                    ..ATOM
                }
            }
            b'(' => {
                let (frame, end) = open(b, i).ok()?;
                open_groups.extend(frame);
                i = end;
                last = None;
                continue;
            }
            b'|' => {
                open_groups.last_mut()?.next_branch();
                i += 1;
                last = None;
                continue;
            }
            b')' if open_groups.len() > 1 => {
                i += 1;
                open_groups.pop()?.close()
            }
            _ => {
                i += 1;
                ATOM
            }
        };
        let top = open_groups.last_mut()?;
        before = (top.empty, top.empty_first);
        top.add(piece);
        last = Some(piece);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(cases: &[&str], why: &str) {
        for p in cases {
            assert_eq!(repeat_divergent(p), Some(why), "{p}");
        }
    }

    #[test]
    fn a_quantifier_needs_something_to_repeat() {
        refused(
            &[
                "^*a",
                "a$+",
                r"\b?a",
                r"a\B{2}",
                r"\A?",
                r"\z*",
                "x|^??",
                "(?m)^{0,1}a",
            ],
            ANCHOR,
        );
        refused(&["a**", "a{2}{3}", "a+?+", "(a)*{2}", "a??*"], QUANTIFIER);
    }

    #[test]
    fn a_turn_that_matches_nothing_is_refused_where_it_shows() {
        refused(
            &[
                "(a?)+",
                "(a*)*",
                "(|a)+",
                "(?:(a)?b?)*",
                "(?:(a)|b*)+",
                "(?<n>a?){2,}",
                "((?:a|b?))+?",
                "(?=(a))*",
            ],
            EMPTY_CAPTURE,
        );
        refused(
            &[
                "(?:a??)+b",
                "(?:a?|b)*",
                "(?:|a)+",
                "(?:b*a*?)*",
                "(?:(?:a?|b)c?)+",
            ],
            EMPTY_FIRST,
        );
        refused(&["(a){0}b", "(?:^b){0,0}?a"], ZERO_TIMES);
        refused(&["(a+?)*", "((?:a+?))*+", "(?>(?<n>a+?)*)b"], LAZY_BODY);
    }

    #[test]
    fn ordinary_repeats_pass() {
        for p in [
            "(a)+",
            "(a?){3}",
            "(a?){0,2}",
            "(a?)?",
            "(?:a*)*",
            "(?:a|b*)+",
            "(?:,\\s*(\\w+)?)*",
            "(?:(a)|b)+",
            "(\\w+\\s*)+",
            "(?:(\\w+?)=(\\d+);)*",
            "(a+?)+",
            "(?:a+?)*",
            "(^)?a",
            "(?:^|,)a",
            "^{a}",
            "[^*]+",
            r"[]*]*",
            r"\^*",
            r"\p{L}*",
            r"(['\x22]).*?\1",
            r"(a)\1*",
            r"(a)\k<1>+",
            "(?i)a*",
            "(?i:a)*",
            "(?=a)*b",
            "(?x) a | ^ * # (",
            "a{0}b",
            "a++b",
            "*a",
            "(a",
            "a)*",
        ] {
            assert_eq!(repeat_divergent(p), None, "{p}");
        }
    }
}
