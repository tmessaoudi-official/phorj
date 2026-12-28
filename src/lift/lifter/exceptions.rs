//! PHP lifter — the EXCEPTION-CLASS analysis behind DEC-421's taxonomy mapping.
//!
//! Three questions are asked of a parsed PHP program, and all three are the SAME walk over the
//! statement tree looking for exception class names:
//!
//!   * [`unmapped_exception_classes`] — which names have no phorj counterpart (→ `// CANNOT LIFT:`);
//!   * [`mapped_error_types`] — which `Core.ErrorModule` types the draft will name (→ its imports);
//!   * [`phorj_error_name`] — what one name becomes.
//!
//! They were three separate recursive walks when this started, which is precisely the shape that
//! rots: the `throw new X` arm was added to two of them and, in one, to the WRONG one — so mapped
//! names were reported as unmappable and the draft carried bogus notes for types it had emitted
//! correctly. A single [`visit_exception_sites`] makes that class of mistake unrepresentable: a new
//! statement form is handled once, for every question at once.

use super::exceptions_exprs::{visit_expr, visit_thrown};
use std::collections::BTreeSet;

thread_local! {
    /// Row 4j (6C): every class the DIRECTORY lift's tree declares, by leaf name — seeded before any
    /// file lifts, as the enum names are, because the class a file throws is usually declared in a
    /// sibling. A single-file lift leaves it empty and sees only its own file.
    static PROJECT_CLASSES: std::cell::RefCell<BTreeSet<String>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
}

/// The directory lift's whole-tree class seed; an empty set clears it.
pub(in crate::lift) fn set_project_class_names(names: BTreeSet<String>) {
    PROJECT_CLASSES.with(|c| *c.borrow_mut() = names);
}

/// The classes one parsed PHP file declares, by leaf name.
pub(in crate::lift) fn class_names_of(prog: &php::PhpProgram) -> BTreeSet<String> {
    prog.items
        .iter()
        .filter_map(|it| match it {
            php::PhpItem::Class(c) => Some(c.name.clone()),
            _ => None,
        })
        .collect()
}
use super::mappings::strip_root_ns;
use crate::lift::ast as php;

/// How a program names an exception class.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Site {
    /// `new X(…)`
    Made,
    /// `class Y extends X`
    Base,
    /// `catch (X $e)`
    Caught,
}

/// The phorj type name for a PHP exception class: the DEC-421 mapping when one exists, else the
/// class's own name with PHP's root marker stripped (`\RuntimeException` and `RuntimeException`
/// agree, which is what lets the `catch` and `new` legs of one program name the same type).
pub(in crate::lift) fn phorj_error_name(php: &str) -> String {
    crate::native::error_prelude::phorj_error_for_php_exception(php)
        .map_or_else(|| strip_root_ns(php).to_string(), str::to_string)
}

/// Every PHP exception class in this program that has NO DEC-421 mapping, sorted and deduped
/// (Invariant 10 — a lifted draft must not vary run to run).
///
/// One `// CANNOT LIFT:` note is emitted per entry, so the draft SAYS what it could not do rather
/// than leaving a name that will simply fail `phg check` with no explanation.
pub(in crate::lift) fn unmapped_exception_classes(prog: &php::PhpProgram) -> Vec<String> {
    // A class the program DECLARES — in this file or, for a directory lift, anywhere in the tree — is
    // its own counterpart (row 4j): the note used to tell the reader to "declare it" about a class
    // declared a few lines up, or in the sibling file every other file throws it from.
    let mut declared = class_names_of(prog);
    PROJECT_CLASSES.with(|c| declared.extend(c.borrow().iter().cloned()));
    collect(prog, |class| {
        let name = strip_root_ns(class);
        (crate::native::error_prelude::phorj_error_for_php_exception(class).is_none()
            && !declared.contains(name.rsplit('\\').next().unwrap_or(name)))
        .then(|| {
            match prog
                .uses
                .iter()
                .find(|u| u.alias.is_none() && u.path.last().is_some_and(|l| l == name))
            {
                Some(u) => u.path.join("\\"),
                None => name.to_string(),
            }
        })
    })
}

/// The `Core.ErrorModule` types this program's exception sites actually map onto, sorted and deduped.
///
/// Only what is USED: importing all six when a program names one would put five unused imports in the
/// draft, which `phg check` then flags as `E-UNUSED-IMPORT`. A lift that fails the very check it
/// exists to pass is worse than no mapping.
pub(in crate::lift) fn mapped_error_types(prog: &php::PhpProgram) -> Vec<String> {
    collect(prog, |class| {
        crate::native::error_prelude::phorj_error_for_php_exception(class).map(str::to_string)
    })
}

/// Run `pick` over every exception class name in `prog`, keeping the `Some` answers sorted + deduped.
fn collect(prog: &php::PhpProgram, pick: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    visit_exception_sites(prog, &mut |class, _| {
        if let Some(v) = pick(class) {
            out.insert(v);
        }
    });
    out.into_iter().collect()
}

/// Call `f` with every PHP exception class name the program NAMES — each `catch` clause type (one per
/// union member) and each `throw new X(…)`.
///
/// Both positions matter and for the same reason: whichever one the draft prints has to resolve. A
/// program that only THROWS a builtin would otherwise emit the mapped name with nothing importing it
/// (`E-INJECTED-TYPE-BARE`), which is how the throw arm came to be added at all.
pub(super) fn visit_exception_sites(prog: &php::PhpProgram, f: &mut impl FnMut(&str, Site)) {
    for it in &prog.items {
        match it {
            php::PhpItem::Function(fun) => visit_body(&fun.body, f),
            php::PhpItem::Class(c) => {
                // Row 4j: a user exception's PHP base (`extends \RuntimeException`) is printed as its
                // DEC-421 counterpart and needs the import. Only a KNOWN base: a user base class is the
                // program's own name, not an exception site.
                if let Some(base) = c.extends.as_deref().filter(|b| {
                    crate::native::error_prelude::phorj_error_for_php_exception(b).is_some()
                }) {
                    f(base, Site::Base);
                }
                for m in &c.members {
                    // An ABSTRACT/interface method has no body — nothing to scan, not an error.
                    if let php::PhpMember::Method(me) = m {
                        if let Some(b) = &me.body {
                            visit_body(b, f);
                        }
                    }
                }
            }
            php::PhpItem::Stmt(s) => visit_body(std::slice::from_ref(s), f),
            // DEC-509 lowers every enum method to a free function, so its `catch`/`throw` types are
            // printed like any other — and need their import like any other. Skipped until scout row
            // 5i found it: a `catch (\RuntimeException $e)` in an enum method lifted to a bare
            // `RuntimeError` with no import (`E-INJECTED-TYPE-BARE`).
            php::PhpItem::Enum(e) => {
                for m in &e.methods {
                    if let Some(b) = &m.body {
                        visit_body(b, f);
                    }
                }
            }
            php::PhpItem::Interface(_) => {}
        }
    }
}

/// Recurse through every nested body — an unmapped catch inside a loop inside an `if` is exactly the
/// one a shallow scan would miss. Exhaustive over `PhpStmt` (Invariant 3): a new statement form that
/// can hold a body extends this arm list in the same change, never a `_`.
pub(super) fn visit_body(body: &[php::PhpStmt], f: &mut impl FnMut(&str, Site)) {
    for s in body {
        match s {
            php::PhpStmt::Try {
                body,
                catches,
                finally_block,
            } => {
                visit_body(body, f);
                for c in catches {
                    for t in &c.types {
                        f(t, Site::Caught);
                    }
                    visit_body(&c.body, f);
                }
                if let Some(fin) = finally_block {
                    visit_body(fin, f);
                }
            }
            php::PhpStmt::If {
                cond,
                then,
                elifs,
                els,
            } => {
                visit_expr(cond, f);
                visit_body(then, f);
                for (c, b) in elifs {
                    visit_expr(c, f);
                    visit_body(b, f);
                }
                if let Some(e) = els {
                    visit_body(e, f);
                }
            }
            // `throw new X(…)` names a type the draft will print. A rethrow (`throw $e`) names none —
            // its type comes from the enclosing catch, which this walk has already seen.
            php::PhpStmt::Throw(e) => visit_thrown(e, f),
            // Every expression a statement holds is walked too: a PHP 8 throw-EXPRESSION (DEC-532)
            // names its class inside one (`return $v ?? throw new \RuntimeException(…)`).
            php::PhpStmt::While { cond, body } => {
                visit_expr(cond, f);
                visit_body(body, f);
            }
            php::PhpStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                for e in [init, cond, step].into_iter().flatten() {
                    visit_expr(e, f);
                }
                visit_body(body, f);
            }
            php::PhpStmt::Foreach { array, body, .. } => {
                visit_expr(array, f);
                visit_body(body, f);
            }
            php::PhpStmt::Block(body) => visit_body(body, f),
            php::PhpStmt::Return(e) => {
                if let Some(e) = e {
                    visit_expr(e, f);
                }
            }
            php::PhpStmt::Expr(e) => visit_expr(e, f),
            php::PhpStmt::Echo(es) => {
                for e in es {
                    visit_expr(e, f);
                }
            }
            php::PhpStmt::Break | php::PhpStmt::Continue => {}
        }
    }
}

#[cfg(test)]
#[path = "exceptions_tests.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "exceptions_extends_tests.rs"]
mod extends_tests;
