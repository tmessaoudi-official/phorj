//! DEC-634 (a): a class declares at most one constructor. Overloaded constructors are not a
//! feature (PHP has one `__construct`), and a second one used to check clean while the legs ran
//! different bodies at `new`. The error sits at each extra `constructor`.

use super::*;

impl Checker {
    pub(in crate::checker) fn reject_dup_ctors(&mut self, c: &crate::ast::ClassDecl) {
        let spans: Vec<Span> = c
            .members
            .iter()
            .filter_map(|m| match m {
                crate::ast::ClassMember::Constructor { span, .. } => Some(*span),
                _ => None,
            })
            .collect();
        for span in spans.into_iter().skip(1) {
            self.err_coded(
                span,
                format!("class `{}` already has a constructor; a class may declare only one", c.name),
                "E-DUP-CTOR",
                Some("give the class one constructor, and add a `static` factory function for each other way to build it".into()),
            );
        }
    }
}
