//! Expression checking: `html"…"` and the other tagged templates, desugared to plain calls.

use super::*;

impl Checker {
    /// Check an `html"…"` literal (core.html Wave 3) and record its type-directed desugaring.
    ///
    /// Each literal chunk becomes `html.raw(chunk)` (author markup is trusted); each `{e}` hole is
    /// resolved **by `e`'s type**: an `Html` value embeds as-is (already safe — lets you nest
    /// builders / other `html"…"`); a `string` is wrapped in `html.text(e)` (auto-escaped — the safe
    /// default for raw data); an `int`/`float`/`bool` is stringified then escaped; anything else is a
    /// clean `E-HTML-HOLE`. The default hole behavior is **escape** — injecting trusted markup
    /// requires writing `{html.raw(x)}` explicitly (unsafe is long, safe is short). The pieces are
    /// concatenated with `html.concat([…])`; the whole tree uses only Wave-1/2 natives, which are
    /// already byte-identical across the three backends, so parity is inherited, not re-proved.
    ///
    /// The replacement is stored by the literal's `Span.start` and applied by [`resolve_html`] after
    /// checking — `check` itself never mutates the AST (it borrows it). Returns [`Ty::Html`].
    pub(in crate::checker) fn check_html(
        &mut self,
        parts: &[crate::ast::StrPart],
        span: Span,
    ) -> Ty {
        use crate::ast::{Expr, StrPart};
        // `html"…"` desugars to `<leaf>.raw/.text/.concat` calls, so the program must import
        // core.html. Resolve whatever leaf maps to it (robust to `import core.html as h;`).
        let leaf = self
            .imports
            .iter()
            .find(|(_, full)| full.as_str() == "Core.Html")
            .map(|(leaf, _)| leaf.clone());
        let leaf = match leaf {
            Some(l) => l,
            None => {
                return self.err_coded(
                    span,
                    "`html\"…\"` requires the Core.Html module",
                    "E-HTML-IMPORT",
                    Some("add `import Core.Html;` (or `import Core.Html as h;`)".into()),
                );
            }
        };
        // Build `<leaf>.<name>(args)` as a plain `Member`-headed call (resolved like any namespaced
        // native by the backends, via the import map). All synthetic nodes carry the literal's span.
        let call = |name: &str, args: Vec<Expr>| -> Expr {
            Expr::Call {
                callee: Box::new(Expr::Member {
                    object: Box::new(Expr::Ident(leaf.clone(), span)),
                    name: name.to_string(),
                    safe: false,
                    sep: crate::ast::MemberSep::Dot,
                    span,
                }),
                args,
                type_args: Vec::new(),
                span,
            }
        };
        let str_lit = |s: &str| Expr::Str(vec![StrPart::Literal(s.to_string())], span);

        let mut elems: Vec<Expr> = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                StrPart::Literal(chunk) => elems.push(call("raw", vec![str_lit(chunk)])),
                StrPart::Expr(e) => {
                    let t = self.check_expr(e);
                    match t {
                        // already an Html fragment — embed verbatim (no double-escape).
                        Ty::Html => elems.push((**e).clone()),
                        // raw text — escape it (the safe default).
                        Ty::String => elems.push(call("text", vec![(**e).clone()])),
                        // primitives stringify (via a one-hole string interp) then escape, for
                        // uniformity — numbers carry no markup but go through the same wall.
                        Ty::Int | Ty::Float | Ty::Bool => {
                            let stringified =
                                Expr::Str(vec![StrPart::Expr(Box::new((**e).clone()))], span);
                            elems.push(call("text", vec![stringified]));
                        }
                        // a poisoned hole already reported its own error; keep going without piling
                        // on, and emit *something* well-typed so the replacement stays buildable.
                        Ty::Error => elems.push(call("text", vec![str_lit("")])),
                        other => {
                            self.err_coded(
                                Self::expr_span(e),
                                format!(
                                    "cannot interpolate `{other}` into html; render it to a string or Html first"
                                ),
                                "E-HTML-HOLE",
                                Some(
                                    "wrap it with `Html.text(…)`/`Html.raw(…)`, or build it with the html builders"
                                        .into(),
                                ),
                            );
                            elems.push(call("text", vec![str_lit("")]));
                        }
                    }
                }
            }
        }

        let replacement = call("concat", vec![Expr::List(elems, span)]);
        self.html_resolutions.insert(span.start, replacement);
        Ty::Html
    }

    /// A general tagged template `tag"…literal{hole}…"` (DEC-212, both modes). The tag is resolved and
    /// the template desugared to a plain call the backends already lower (stored keyed by span, applied
    /// by `resolve_html`), so no backend sees the node — the same erased-sugar discipline as `html"…"`.
    ///
    /// - **Function mode** — `tag` is a (non-overloaded) free function: desugar to
    ///   `tag([literal chunks], [hole exprs])` (JS-style; the handler owns rendering/escaping). The
    ///   result type is the function's return type; a wrong-shaped handler is a normal call type error.
    /// - **Protocol mode** — `tag` is an imported module or a type providing `raw`/`text`/`concat`:
    ///   desugar to `tag.concat([tag.raw(lit), tag.text(hole), …])` (escape-by-default kernel, like
    ///   `html`). Holes are stringified then `text()`-escaped, so a protocol tag takes primitive holes.
    pub(in crate::checker) fn check_tagged_template(
        &mut self,
        tag: &str,
        parts: &[crate::ast::StrPart],
        span: Span,
    ) -> Ty {
        use crate::ast::{Expr, StrPart};
        let str_lit = |s: &str| Expr::Str(vec![StrPart::Literal(s.to_string())], span);

        // FUNCTION MODE: a non-overloaded free function named `tag`.
        if self.visible_fn(tag).is_some_and(|sigs| sigs.len() == 1) {
            let literals: Vec<Expr> = parts
                .iter()
                .filter_map(|p| match p {
                    StrPart::Literal(s) => Some(str_lit(s)),
                    StrPart::Expr(_) => None,
                })
                .collect();
            let holes: Vec<Expr> = parts
                .iter()
                .filter_map(|p| match p {
                    StrPart::Expr(e) => Some((**e).clone()),
                    StrPart::Literal(_) => None,
                })
                .collect();
            let replacement = Expr::Call {
                callee: Box::new(Expr::Ident(tag.to_string(), span)),
                args: vec![
                    self.template_side(tag, 0, literals, span),
                    self.template_side(tag, 1, holes, span),
                ],
                type_args: Vec::new(),
                span,
            };
            let ty = self.check_expr(&replacement);
            self.html_resolutions.insert(span.start, replacement);
            return ty;
        }

        // PROTOCOL MODE: an imported module or a type providing raw/text/concat.
        if self.imports.contains_key(tag) || self.classes.contains_key(tag) {
            let call = |name: &str, args: Vec<Expr>| -> Expr {
                Expr::Call {
                    callee: Box::new(Expr::Member {
                        object: Box::new(Expr::Ident(tag.to_string(), span)),
                        name: name.to_string(),
                        safe: false,
                        sep: crate::ast::MemberSep::Dot,
                        span,
                    }),
                    args,
                    type_args: Vec::new(),
                    span,
                }
            };
            let mut elems: Vec<Expr> = Vec::with_capacity(parts.len());
            for part in parts {
                match part {
                    StrPart::Literal(chunk) => elems.push(call("raw", vec![str_lit(chunk)])),
                    StrPart::Expr(e) => {
                        // Stringify the hole (primitives auto-stringify via a one-hole interp), then
                        // escape via `text()` — the safe default. A non-stringifiable hole errors there.
                        let stringified =
                            Expr::Str(vec![StrPart::Expr(Box::new((**e).clone()))], span);
                        elems.push(call("text", vec![stringified]));
                    }
                }
            }
            let replacement = call("concat", vec![Expr::List(elems, span)]);
            let ty = self.check_expr(&replacement);
            self.html_resolutions.insert(span.start, replacement);
            return ty;
        }

        self.err_coded(
            span,
            format!("unknown template tag `{tag}`"),
            "E-UNKNOWN-TAG",
            Some(
                "a template tag must be a function `(List<string>, List<H>) -> R` (function mode) or a module/type providing `raw`/`text`/`concat` (protocol mode)"
                    .into(),
            ),
        )
    }

    /// One argument of a function-mode template: the list of `items`, or, with none, the empty list
    /// of the type the handler declares there.
    fn template_side(
        &self,
        tag: &str,
        at: usize,
        items: Vec<crate::ast::Expr>,
        span: Span,
    ) -> crate::ast::Expr {
        use crate::ast::Expr;
        let sigs = self.funcs.get(tag);
        match sigs.and_then(|sigs| sigs.first()?.params.get(at)) {
            Some(Ty::List(elem)) if items.is_empty() => Expr::NewColl {
                kind: crate::ast::CollKind::List,
                args: vec![crate::checker::rewrite_pipe::materialize::ty_to_ast_type(
                    elem, span,
                )],
                span,
            },
            _ => Expr::List(items, span),
        }
    }
}
