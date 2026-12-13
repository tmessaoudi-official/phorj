//! The visible text of a parsed HTML tree (DEC-747 (a)): what `HtmlDocument.text()` and `HtmlNode.text()`
//! return. These tables are the one source of the element lists and the whitespace set; the PHP leg's
//! walk is to be emitted from them, so the two legs cannot drift.

use super::dom::{Document, Node};

/// Elements whose content is never rendered: skipped with everything inside them.
pub const SKIPPED: &[&str] = &["noscript", "script", "style", "template"];

/// Elements that put a whitespace boundary before and after their content: those the HTML Standard's
/// rendering section (§ 15.3) displays as a block, a list item or a table box, and `br`, which it renders
/// as a line break. Elements it hides (`head`, `title`, `meta`, …) are not skipped: DEC-747 (a) skips the
/// four in [`SKIPPED`] only, and a hidden element's text is rare in a page body. Sorted, for binary search.
pub const BOUNDARY: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "br",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "html",
    "legend",
    "li",
    "listing",
    "main",
    "menu",
    "nav",
    "ol",
    "optgroup",
    "option",
    "p",
    "plaintext",
    "pre",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
    "xmp",
];

/// The characters collapsed into one space: Unicode `White_Space` (what `char::is_whitespace`
/// tests), no-break spaces included. Written as ranges so the PHP leg emits the same class.
pub const WHITESPACE: &[(char, char)] = &[
    ('\u{9}', '\u{D}'),
    ('\u{20}', '\u{20}'),
    ('\u{85}', '\u{85}'),
    ('\u{A0}', '\u{A0}'),
    ('\u{1680}', '\u{1680}'),
    ('\u{2000}', '\u{200A}'),
    ('\u{2028}', '\u{2029}'),
    ('\u{202F}', '\u{202F}'),
    ('\u{205F}', '\u{205F}'),
    ('\u{3000}', '\u{3000}'),
];

pub fn is_space(c: char) -> bool {
    WHITESPACE.iter().any(|&(a, b)| a <= c && c <= b)
}

enum Step {
    Enter(usize),
    Boundary,
}

/// The visible text of `root` and everything under it: skipped elements dropped, a space at each
/// boundary element's start and end, whitespace runs collapsed to one space, trimmed.
pub fn visible_text(doc: &Document, root: usize) -> String {
    let mut raw = String::new();
    let mut stack = vec![Step::Enter(root)];
    while let Some(step) = stack.pop() {
        let id = match step {
            Step::Boundary => {
                raw.push(' ');
                continue;
            }
            Step::Enter(id) => id,
        };
        match &doc.nodes[id] {
            Node::Text(t) => raw.push_str(t),
            Node::Element {
                name,
                html,
                children,
                ..
            } => {
                if *html && SKIPPED.binary_search(&name.as_str()).is_ok() {
                    continue;
                }
                let boundary = *html && BOUNDARY.binary_search(&name.as_str()).is_ok();
                if boundary {
                    raw.push(' ');
                    stack.push(Step::Boundary);
                }
                stack.extend(children.iter().rev().map(|&c| Step::Enter(c)));
            }
            Node::Other { children } => {
                stack.extend(children.iter().rev().map(|&c| Step::Enter(c)))
            }
        }
    }
    collapse(&raw)
}

/// Whitespace runs to one space, trimmed.
pub fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split(is_space).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}
