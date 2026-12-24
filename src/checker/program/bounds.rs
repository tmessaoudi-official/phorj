//! The bound of a type parameter names a type a class can extend, implement or use: anything else is met
//! by nothing, so the declaration is wrong, not each use of it (UNKNOWN-BOUND-ACCEPTED).

use super::*;
use crate::ast::{ClassMember, FunctionDecl, Item};

impl Checker {
    pub(super) fn check_bound_names(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(f) => self.check_fn_bound_names(f),
                Item::Class(c) => {
                    self.check_bounds_exist(&c.type_param_bounds, c.span);
                    self.check_member_bound_names(&c.members);
                }
                Item::Trait(t) => self.check_member_bound_names(&t.members),
                Item::Enum(e) => self.check_bounds_exist(&e.type_param_bounds, e.span),
                Item::Interface(i) => i.methods.iter().for_each(|m| self.check_fn_bound_names(m)),
                Item::Import { .. } | Item::TypeAlias { .. } | Item::Test { .. } => {}
            }
        }
    }

    fn check_member_bound_names(&mut self, members: &[ClassMember]) {
        for m in members {
            if let ClassMember::Method(f) = m {
                self.check_fn_bound_names(f);
            }
        }
    }

    fn check_fn_bound_names(&mut self, f: &FunctionDecl) {
        self.check_bounds_exist(&f.type_param_bounds, f.span);
    }

    fn check_bounds_exist(&mut self, bounds: &[(String, String)], span: Span) {
        for (param, b) in bounds {
            let known = self.classes.contains_key(b)
                || self.interfaces.contains_key(b)
                || self.enums.contains_key(b)
                || self.is_known_bound(b)
                || crate::checker::key_carry::is_carried(b)
                // One without its import has its own report (`E-INJECTED-TYPE-BARE`).
                || crate::checker::enforce_injected::module_of(b).is_some();
            if known {
                continue;
            }
            self.err_coded(
                span,
                format!("the bound `{param}: {b}` names no interface, class or enum"),
                "E-UNKNOWN-TYPE",
                Some(
                    "a bound is a type the argument extends or implements; declare or import it"
                        .into(),
                ),
            );
        }
    }
}
