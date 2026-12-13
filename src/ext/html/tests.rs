//! The parser and the visible-text walk against PHP's own `Dom\HTMLDocument` (the PHP leg's parser), on
//! 48 cases built to stress tree construction: foster parenting, the adoption agency, implied and stray
//! tags, `template`, `noscript` with scripting off, foreign content and its integration points, entities,
//! NUL and CR handling. `testdata/expected.txt` is PHP's output (see `testdata/oracle.php`); this test
//! prints the same lines from html5ever's tree.

use super::dom::{Document, Node};
use super::text::{is_space, visible_text, BOUNDARY, SKIPPED, WHITESPACE};

const CASES: &str = include_str!("testdata/cases.html");
const EXPECTED: &str = include_str!("testdata/expected.txt");

fn element_name(doc: &Document, id: usize) -> &str {
    match &doc.nodes[id] {
        Node::Element { name, .. } => name,
        _ => "",
    }
}

/// The oracle's format: per case, the elements in preorder, the document's text, each element's text.
fn render(cases: &str) -> String {
    let mut out = String::new();
    for (i, case) in cases.split("\n=====\n").enumerate() {
        let doc = Document::parse(case);
        let names: Vec<&str> = doc
            .elements
            .iter()
            .map(|&e| element_name(&doc, e))
            .collect();
        out.push_str(&format!("#{i} elements: {}\n", names.join(",")));
        out.push_str(&format!("#{i} text: [{}]\n", visible_text(&doc, 0)));
        for (k, &e) in doc.elements.iter().enumerate() {
            out.push_str(&format!("#{i} {k}: [{}]\n", visible_text(&doc, e)));
        }
    }
    out
}

#[test]
fn trees_and_visible_text_match_php_dom_on_every_case() {
    let got = render(CASES);
    assert_eq!(
        CASES.split("\n=====\n").count(),
        48,
        "the fixture holds 48 cases"
    );
    for (n, (g, e)) in got.lines().zip(EXPECTED.lines()).enumerate() {
        assert_eq!(
            g,
            e,
            "first difference at line {} of testdata/expected.txt",
            n + 1
        );
    }
    assert_eq!(got.lines().count(), EXPECTED.lines().count(), "line counts");
}

#[test]
fn tables_are_sorted_for_binary_search() {
    assert!(SKIPPED.windows(2).all(|w| w[0] < w[1]));
    assert!(BOUNDARY.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn whitespace_table_is_unicode_white_space() {
    assert!(!WHITESPACE.is_empty());
    for c in (0..=0x10FFFFu32).filter_map(char::from_u32) {
        assert_eq!(is_space(c), c.is_whitespace(), "{c:?}");
    }
}

/// Parsing, flattening, walking and dropping are iterative: a page nested far deeper than any real one
/// must not overflow the small stack of a test thread (2 MiB by default). Unclosed `<b>` tags nest one
/// inside the other and parse in linear time; nested block elements are quadratic in the WHATWG
/// algorithm itself (each start tag scans the open-element stack for a `p` in button scope), in
/// html5ever as in PHP's lexbor, so they are kept shallow here.
#[test]
fn deep_nesting_does_not_overflow_the_stack() {
    let depth = 200_000;
    let doc = Document::parse(&format!("{}x", "<b>".repeat(depth)));
    assert_eq!(
        doc.elements.len(),
        depth + 3,
        "html, head, body and every b"
    );
    let deepest = *doc.elements.last().expect("elements");
    let mut ancestors = 0;
    let mut at = deepest;
    while let Node::Element {
        parent: Some(p), ..
    } = &doc.nodes[at]
    {
        ancestors += 1;
        at = *p;
    }
    assert_eq!(
        ancestors,
        depth + 2,
        "a parent step from each b (the first one's is body), then body to html, html to the document"
    );
    assert_eq!(visible_text(&doc, 0), "x");
    let blocks = 2_000;
    let page = format!("{}deep{}", "<div>".repeat(blocks), "</div>".repeat(blocks));
    assert_eq!(visible_text(&Document::parse(&page), 0), "deep");
}
