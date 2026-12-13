//! The parsed HTML tree behind `HtmlDocument` (DEC-469, DEC-749 (a)): html5ever builds it through our
//! own `TreeSink` ([`super::sink`]; never `markup5ever_rcdom`, which is a test sink), then it is flattened
//! into this arena, read by index. Elements are numbered in document preorder; `<template>` contents are
//! a separate fragment, never a child, so they are neither numbered nor walked. PHP's `Dom\HTMLDocument`
//! does the same (`getElementsByTagName('*')` skips them), which is what lets an element's preorder
//! index name the same element on every leg.

use super::sink::{Handle, Kind, Sink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{ns, parse_document, ParseOpts, QualName};

/// One node of the flattened tree.
#[derive(Debug)]
pub enum Node {
    /// An element: its local name (lowercase for HTML elements), whether it is in the HTML namespace,
    /// its attributes in source order (`(name, value)`), its children's ids and its parent's id.
    Element {
        name: String,
        html: bool,
        attrs: Vec<(String, String)>,
        children: Vec<usize>,
        parent: Option<usize>,
    },
    Text(String),
    /// The document node, comments, doctypes, processing instructions: children only.
    Other {
        children: Vec<usize>,
    },
}

/// A parsed document: the arena (id 0 is the document node) and its elements' ids in preorder.
#[derive(Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub elements: Vec<usize>,
}

impl Document {
    /// Parse `source` as an HTML document the way a browser with scripting disabled does. PHP's
    /// `Dom\HTMLDocument` parses with scripting off too: a `<noscript>` in `<head>` keeps its markup out
    /// of it. Never fails: the WHATWG algorithm recovers from every input.
    pub fn parse(source: &str) -> Document {
        let mut opts = ParseOpts::default();
        opts.tree_builder.scripting_enabled = false;
        let root = parse_document(Sink::default(), opts).one(StrTendril::from(source));
        flatten(&root)
    }
}

/// The attribute name as the DOM reports it: the local name, prefixed for a namespaced attribute
/// (`xlink:href`), which is what `getAttribute` matches.
fn attr_name(name: &QualName) -> String {
    match &name.prefix {
        Some(p) => format!("{p}:{}", name.local),
        None => name.local.to_string(),
    }
}

fn flatten(root: &Handle) -> Document {
    let mut doc = Document {
        nodes: Vec::new(),
        elements: Vec::new(),
    };
    // Iterative preorder, so a deeply nested page cannot overflow the stack: (node, parent id).
    let mut stack: Vec<(Handle, Option<usize>)> = vec![(root.clone(), None)];
    while let Some((node, parent)) = stack.pop() {
        let id = doc.nodes.len();
        let flat = match &node.kind {
            Kind::Element { name, attrs, .. } => {
                doc.elements.push(id);
                Node::Element {
                    name: name.local.to_string(),
                    html: name.ns == ns!(html),
                    attrs: attrs
                        .borrow()
                        .iter()
                        .map(|a| (attr_name(&a.name), a.value.to_string()))
                        .collect(),
                    children: Vec::new(),
                    parent,
                }
            }
            Kind::Text(t) => Node::Text(t.borrow().clone()),
            Kind::Document | Kind::Other => Node::Other {
                children: Vec::new(),
            },
        };
        doc.nodes.push(flat);
        if let Some(p) = parent {
            // Only elements and `Other` nodes are ever pushed as parents (text nodes have no children).
            if let Node::Element { children, .. } | Node::Other { children } = &mut doc.nodes[p] {
                children.push(id);
            }
        }
        for child in node.children.borrow().iter().rev() {
            stack.push((child.clone(), Some(id)));
        }
    }
    doc
}
