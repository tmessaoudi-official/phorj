//! Where a program uses green threads: the walk behind the transpiler's refusal (Invariant 14).
//!
//! `spawn` alone was the old test, so a program that only held a `Channel` (a buffered one, or one in
//! the type of an unused function) was transpiled to a call of a PHP class that does not exist.
//! `Channel` and `Task` are reserved names, and `Channel.create()` needs a `Channel<T>` annotation, so
//! the two type names and `spawn` cover every use.
use super::{Ctx, Rule};
use crate::ast::Program;
use crate::diagnostic::{Diagnostic, Stage};
use crate::token::Span;

/// PHP has no green threads, and running the tasks one after the other would change what the program
/// does: no legal PHP exists for any use of them.
const E_CONCURRENCY_NO_PHP: &str = "E-CONCURRENCY-NO-PHP";

/// The refusal for the first use of `spawn`, `Channel` or `Task` in `prog`, in any position: a call, a
/// type, a field, a trait body, a function nobody calls. `None` when there is none.
pub(crate) fn concurrency_use(prog: &Program) -> Option<String> {
    let mut found = Vec::new();
    Ctx::over(prog, Rule::Concurrency).walk_items(prog, &mut found);
    let d = found.first()?;
    Some(concurrency_refusal(&d.message, d.line, d.col))
}

pub(super) fn check_name(name: &str, span: Span, found: &mut Vec<Diagnostic>) {
    if name == "Channel" || name == "Task" {
        note(name, span, found);
    }
}

/// Record one use; the message is the word the program wrote.
pub(super) fn note(what: &str, span: Span, found: &mut Vec<Diagnostic>) {
    found.push(Diagnostic::new(Stage::Type, what, span.line, span.col));
}

/// The text of the refusal, in the shape of the other ladder refusals (`cli::ladder`).
pub(crate) fn concurrency_refusal(what: &str, line: u32, col: u32) -> String {
    format!(
        "transpile error at {line}:{col}: `{what}` cannot be transpiled to PHP, which has no green \
         threads\n  [{E_CONCURRENCY_NO_PHP}]\n  hint: a program that uses `spawn`, `Task` or `Channel` \
         runs with `phg run` only"
    )
}
