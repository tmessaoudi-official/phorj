//! The `html` extension (G8, DEC-469, DEC-747 (a), DEC-749 (a)): `HtmlDocument`. A page is parsed by
//! html5ever (the WHATWG tree-construction algorithm, as browsers and PHP's `Dom\HTMLDocument` run it)
//! through our own sink, flattened into an arena whose elements are numbered in document preorder, and
//! read from there: its visible text today, attributes and CSS selection next (plan
//! `docs/plans/2026-12-13-html-document.plan.md`).

pub mod dom;
mod sink;
pub mod text;

#[cfg(test)]
mod tests;
