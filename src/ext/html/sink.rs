//! Our html5ever `TreeSink`: the mutable tree the WHATWG tree-construction algorithm builds (with its
//! re-parenting, foster parenting and adoption-agency moves), flattened afterwards by [`super::dom`].
//! Every `TreeSink` method whose default would change the tree is implemented here: a missing
//! `is_mathml_annotation_xml_integration_point` moved a `<div>` out of an
//! `<annotation-xml encoding="text/html">` where PHP's parser keeps it (found by the parity cases,
//! 2026-12-13).

use html5ever::tendril::StrTendril;
use html5ever::tree_builder::{ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, QualName};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub(super) enum Kind {
    Document,
    Element {
        name: QualName,
        attrs: RefCell<Vec<Attribute>>,
        /// A `<template>`'s contents: a separate fragment, never one of its children.
        template: Option<Handle>,
        /// `annotation-xml` whose `encoding` is `text/html` or `application/xhtml+xml`: an HTML
        /// integration point, so an HTML start tag inside it nests there.
        integration_point: bool,
    },
    Text(RefCell<String>),
    /// Comments, doctypes, processing instructions, template fragments.
    Other,
}

pub(super) struct SinkNode {
    pub(super) kind: Kind,
    parent: Cell<Option<Weak<SinkNode>>>,
    pub(super) children: RefCell<Vec<Handle>>,
}

pub(super) type Handle = Rc<SinkNode>;

/// Dropping a deep tree node by node would recurse once per level and overflow the stack on a deeply
/// nested page: children (and template contents) are moved out onto a heap stack first.
impl Drop for SinkNode {
    fn drop(&mut self) {
        let mut pending: Vec<Handle> = std::mem::take(self.children.get_mut());
        if let Kind::Element { template, .. } = &mut self.kind {
            pending.extend(template.take());
        }
        while let Some(node) = pending.pop() {
            if let Ok(mut node) = Rc::try_unwrap(node) {
                pending.extend(std::mem::take(node.children.get_mut()));
                if let Kind::Element { template, .. } = &mut node.kind {
                    pending.extend(template.take());
                }
            }
        }
    }
}

fn new_node(kind: Kind) -> Handle {
    Rc::new(SinkNode {
        kind,
        parent: Cell::new(None),
        children: RefCell::new(Vec::new()),
    })
}

fn parent_of(node: &Handle) -> Option<Handle> {
    let weak = node.parent.take();
    let up = weak.as_ref().and_then(Weak::upgrade);
    node.parent.set(weak);
    up
}

fn detach(node: &Handle) {
    if let Some(parent) = parent_of(node) {
        parent
            .children
            .borrow_mut()
            .retain(|c| !Rc::ptr_eq(c, node));
    }
    node.parent.set(None);
}

fn position_in(parent: &Handle, child: &Handle) -> Option<usize> {
    parent
        .children
        .borrow()
        .iter()
        .position(|c| Rc::ptr_eq(c, child))
}

/// Append text to `parent`, merged into a text node already last there (as the DOM does).
fn append_text(parent: &Handle, text: &str) {
    if let Some(last) = parent.children.borrow().last() {
        if let Kind::Text(t) = &last.kind {
            t.borrow_mut().push_str(text);
            return;
        }
    }
    let node = new_node(Kind::Text(RefCell::new(text.to_string())));
    node.parent.set(Some(Rc::downgrade(parent)));
    parent.children.borrow_mut().push(node);
}

pub(super) struct Sink {
    document: Handle,
}

impl Default for Sink {
    fn default() -> Self {
        Sink {
            document: new_node(Kind::Document),
        }
    }
}

#[derive(Debug)]
pub(super) struct Name<'a>(&'a QualName);

impl ElemName for Name<'_> {
    fn ns(&self) -> &html5ever::Namespace {
        &self.0.ns
    }
    fn local_name(&self) -> &html5ever::LocalName {
        &self.0.local
    }
}

impl TreeSink for Sink {
    type Handle = Handle;
    type Output = Handle;
    type ElemName<'a> = Name<'a>;

    fn finish(self) -> Handle {
        self.document
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        self.document.clone()
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> Name<'a> {
        match &target.kind {
            Kind::Element { name, .. } => Name(name),
            // html5ever's contract: it asks the name of the elements it created, never of another node.
            _ => unreachable!("html5ever asked the name of a non-element"),
        }
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let template = flags.template.then(|| new_node(Kind::Other));
        new_node(Kind::Element {
            name,
            attrs: RefCell::new(attrs),
            template,
            integration_point: flags.mathml_annotation_xml_integration_point,
        })
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &Handle) -> bool {
        matches!(
            handle.kind,
            Kind::Element {
                integration_point: true,
                ..
            }
        )
    }

    fn create_comment(&self, _text: StrTendril) -> Handle {
        new_node(Kind::Other)
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Handle {
        new_node(Kind::Other)
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        match child {
            NodeOrText::AppendText(text) => append_text(parent, &text),
            NodeOrText::AppendNode(node) => {
                detach(&node);
                node.parent.set(Some(Rc::downgrade(parent)));
                parent.children.borrow_mut().push(node);
            }
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev: &Handle,
        child: NodeOrText<Handle>,
    ) {
        if parent_of(element).is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {
        self.append(
            &self.document,
            NodeOrText::AppendNode(new_node(Kind::Other)),
        );
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        match &target.kind {
            Kind::Element {
                template: Some(contents),
                ..
            } => contents.clone(),
            // html5ever's contract: it asks only for the contents of an element created with `flags.template`.
            _ => unreachable!("html5ever asked the contents of a non-template"),
        }
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        Rc::ptr_eq(x, y)
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let Some(parent) = parent_of(sibling) else {
            return;
        };
        let node = match child {
            NodeOrText::AppendText(text) => {
                // Merged into the text node just before the sibling, as the DOM does.
                if let Some(at) = position_in(&parent, sibling).filter(|&at| at > 0) {
                    if let Kind::Text(t) = &parent.children.borrow()[at - 1].kind {
                        t.borrow_mut().push_str(&text);
                        return;
                    }
                }
                new_node(Kind::Text(RefCell::new(text.to_string())))
            }
            NodeOrText::AppendNode(node) => {
                detach(&node);
                node
            }
        };
        // Looked up after the detach, which may have moved the sibling when the node had the same parent.
        let at = position_in(&parent, sibling).unwrap_or(parent.children.borrow().len());
        node.parent.set(Some(Rc::downgrade(&parent)));
        parent.children.borrow_mut().insert(at, node);
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        if let Kind::Element { attrs: have, .. } = &target.kind {
            let mut have = have.borrow_mut();
            for a in attrs {
                if !have.iter().any(|h| h.name == a.name) {
                    have.push(a);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        detach(target);
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let moved: Vec<Handle> = node.children.borrow_mut().drain(..).collect();
        for child in moved {
            child.parent.set(Some(Rc::downgrade(new_parent)));
            new_parent.children.borrow_mut().push(child);
        }
    }
}
