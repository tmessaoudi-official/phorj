//! `E-FINAL-PARENT-METHOD` (DEC-367): a throwable class may not carry a method PHP's `Exception`
//! declares `final` — its own, one composed from a trait, or one a `rename … as` binds under that name.

use super::*;
use crate::ast::{ClassDecl, ClassMember, Item, Program, Resolution};
use crate::token::Span;

impl Checker {
    /// DEC-367 (Invariant-1 breach) — a throwable class may not define a method that PHP's `Exception`
    /// declares `final`.
    ///
    /// A phorj class implementing `Error` transpiles to one extending `Exception`. PHP marks seven of
    /// `Exception`'s methods `final`, so defining one of them emitted a program that BOTH Rust backends
    /// ran happily while the PHP leg died at runtime with
    /// `Fatal error: Cannot override final method Exception::getMessage()`. Reproduced on php-8.5.8.
    ///
    /// Rejected at CHECK time, so the failure is one diagnostic at the declaration instead of a runtime
    /// fatal on one leg only. Renaming on emission was explicitly REJECTED by the ruling: the program
    /// would keep running while silently diverging from what the author wrote, and anything catching it
    /// as a PHP `Exception` would break.
    ///
    /// The existing `E-RESERVED-NAME` guard (DEC-202) covers colliding class NAMES; this is its method
    /// counterpart, which that guard did not reach.
    pub(super) fn check_final_parent_method_collisions(
        &mut self,
        program: &Program,
        c: &ClassDecl,
    ) {
        for (name, span) in final_named_methods(program, c) {
            self.err_coded(
                span,
                format!(
                    "`{}` implements `Error`, so it transpiles to a class extending PHP's `Exception` — and `{}` is `final` there, which PHP refuses to override",
                    c.name, name
                ),
                "E-FINAL-PARENT-METHOD",
                Some(format!(
                    "rename it (e.g. `{}Text`), or expose the value through a field — `Error`'s message is already carried by its constructor",
                    name
                )),
            );
        }
    }
}

/// Every method name the class ends up with on the PHP leg that is final on `Exception`, with the span
/// to report: its own methods, each `use`d trait's methods, and each `rename T.m as n` target. A trait's
/// members are flattened into the class before any backend and emitted as a PHP `use`, so a composed
/// `getMessage` is as fatal there as an own one. An `exclude T.m` does not help: PHP's `use T` imports
/// every method of `T`, and an exclusion lowers to `insteadof`, which still leaves one source in the class.
fn final_named_methods(program: &Program, c: &ClassDecl) -> Vec<(String, Span)> {
    // PHP method names ignore letter case.
    let is_final = |n: &str| {
        FINAL_EXCEPTION_METHODS
            .iter()
            .any(|f| f.eq_ignore_ascii_case(n))
    };
    let mut out = Vec::new();
    for m in &c.members {
        if let ClassMember::Method(f) = m {
            if is_final(&f.name) {
                out.push((f.name.clone(), f.span));
            }
        }
    }
    for u in &c.uses {
        let Some(t) = program.items.iter().find_map(|i| match i {
            Item::Trait(t) if t.name == u.name => Some(t),
            _ => None,
        }) else {
            continue;
        };
        for m in &t.members {
            let ClassMember::Method(f) = m else { continue };
            if is_final(&f.name) {
                out.push((f.name.clone(), u.span));
            }
        }
    }
    for r in &c.resolutions {
        if let Resolution::Rename { as_name, span, .. } = r {
            if is_final(as_name) {
                out.push((as_name.clone(), *span));
            }
        }
    }
    out
}

/// The methods PHP declares `final` on `Exception` (DEC-367). [Verified against php-8.5.8 by
/// reflection — `(new ReflectionClass('Exception'))->getMethods()` filtered on `isFinal()` — rather than
/// from memory.] `__construct` and `__toString` are NOT final and stay overridable, which is what lets a
/// throwable carry its own constructor and `#[ToString]`.
const FINAL_EXCEPTION_METHODS: &[&str] = &[
    "getMessage",
    "getCode",
    "getFile",
    "getLine",
    "getTrace",
    "getPrevious",
    "getTraceAsString",
];
