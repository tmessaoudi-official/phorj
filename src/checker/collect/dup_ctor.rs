//! DEC-634 (a): a class declares at most one constructor. Overloaded constructors are not a
//! feature (PHP has one `__construct`), and a second one used to check clean while the legs ran
//! different bodies at `new`. The error sits at each extra `constructor`. A trait declares its
//! members with the class grammar, so the same rule holds there.

use super::*;

impl Checker {
    pub(in crate::checker) fn reject_dup_ctors(
        &mut self,
        kind: &str,
        name: &str,
        members: &[crate::ast::ClassMember],
    ) {
        let spans: Vec<Span> = members
            .iter()
            .filter_map(|m| match m {
                crate::ast::ClassMember::Constructor { span, .. } => Some(*span),
                _ => None,
            })
            .collect();
        for span in spans.into_iter().skip(1) {
            self.err_coded(
                span,
                format!("{kind} `{name}` already has a constructor; a {kind} may declare only one"),
                "E-DUP-CTOR",
                Some("give the class one constructor, and add a `static` factory function for each other way to build it".into()),
            );
        }
    }
}
