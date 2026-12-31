//! Program pass — the run-once start of a served program, `#[Entry(kind: EntryKind.WebStart)]`
//! (DEC-761). `phg serve` runs the `Web` entry on every worker, so what must happen once (draw a token,
//! print a banner, clear a folder) belongs here; its value is given to the `Web` entry. Each worker is a
//! thread with its own copy of the program, so the value crosses threads: only plain data does.

use super::*;
use crate::ast::FunctionDecl;

impl Checker {
    /// The shapes of the start function and of the web entry that takes its value. The at-most-one rule
    /// is `check_entry_points`'.
    pub(super) fn check_web_start(&mut self, program: &Program) {
        let Some((class, start)) = crate::ast::web_start_for(program) else {
            return;
        };
        let name = &start.name;
        if let Some(class) = class {
            self.entry_sig(
                start.span,
                format!("the start function `{class}.{name}` is a class method"),
                "make it a top-level function",
            );
            return;
        }
        if !start.params.is_empty() {
            self.entry_sig(
                start.span,
                format!("the start function `{name}` takes a parameter"),
                "a start function takes only `#[Config]` values; it gives one to the `Web` entry",
            );
            return;
        }
        let Some(value) = self.entry_fn_sig(start).map(|(_, ret)| ret) else {
            return; // reported with the function itself
        };
        if matches!(value, Ty::Error) {
            return;
        }
        if !plain_data(&value) {
            self.entry_sig(
                start.span,
                format!("the start function `{name}` returns `{value}`, which is not plain data"),
                "its value is copied to every worker: return a `string`, `int`, `bool`, `bytes`, or \
                 a list or map of them",
            );
            return;
        }
        let Some((_, web)) = crate::ast::entry_for(program, crate::ast::EntryRole::Web) else {
            self.entry_sig(
                start.span,
                format!("the start function `{name}` has no `Web` entry to start"),
                "add `#[Entry(kind: EntryKind.Web)] function web(…): void`, which takes its value",
            );
            return;
        };
        let takes_it = self
            .entry_fn_sig(web)
            .is_none_or(|(params, ret)| params == [value.clone()] && ret == Ty::Void);
        if !takes_it {
            self.entry_sig(
                web.span,
                format!(
                    "the `Web` entry `{}` does not take the value of the start function `{name}`",
                    web.name
                ),
                &format!("write `function {}({value} …): void`", web.name),
            );
        }
    }

    /// The signature of `f` itself: others may have its name.
    fn entry_fn_sig(&self, f: &FunctionDecl) -> Option<(Vec<Ty>, Ty)> {
        let own = |s: &&FnSig| matches!(&s.decl, Some((_, at)) if *at == f.span.start);
        let sig = self.funcs.get(&f.name)?.iter().find(own)?;
        Some((sig.params.clone(), sig.ret.clone()))
    }

    fn entry_sig(&mut self, span: Span, msg: String, hint: &str) {
        self.err_coded(span, msg, "E-ENTRY-SIG", Some(hint.into()));
    }
}

/// What can be copied to a worker: strings, integers, booleans, bytes, and lists and maps of them.
fn plain_data(t: &Ty) -> bool {
    match t {
        Ty::String | Ty::Int | Ty::Bool | Ty::Bytes => true,
        Ty::List(e) => plain_data(e),
        Ty::Map(k, v) => plain_data(k) && plain_data(v),
        _ => false,
    }
}
