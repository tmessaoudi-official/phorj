//! Member-level visibility (`public` / `internal` / `protected` / `private`) and the rules for
//! deriving it from a modifier set.
//!
//! Split out of `mod.rs` (Invariant 13): it is a self-contained value type with its own derivation
//! rules, unrelated to the `Checker` state the module root otherwise holds.

use super::*;
use crate::ast::Modifier;
/// Member-level visibility (Feature A — `const` class constants). Distinct from `ast::Visibility`
/// (declaration/file scope): a *member* is `public` (default), `protected`, or `private`, derived from
/// the `Modifier::{Public,Private,Protected}` set. Const access is the one site Phorj enforces member
/// visibility — required because the transpiler emits a PHP `private const`, which PHP would reject if
/// read from outside the class (a `run`↔PHP byte-identity break otherwise).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::checker) enum MemberVis {
    Public,
    /// Q-B DV-3: package-subtree-visible — reachable from the declaring class's package and its
    /// descendant packages (the same subtree meaning as top-level `internal`). Enforced via the
    /// package derived from mangled names; erases to PHP `public` (PHP has no package concept).
    Internal,
    Protected,
    Private,
}

impl MemberVis {
    /// The member visibility carried by a modifier set: `private` > `protected` > `public` (default).
    /// DEC-241: the SET visibility carried by a modifier set — `Some(Private)` for
    /// `private(set)`, `Some(Protected)` for `protected(set)`, `None` when symmetric.
    pub(in crate::checker) fn set_of(mods: &[crate::ast::Modifier]) -> Option<MemberVis> {
        use Modifier as M;
        if mods.contains(&M::PrivateSet) {
            Some(MemberVis::Private)
        } else if mods.contains(&M::ProtectedSet) {
            Some(MemberVis::Protected)
        } else {
            None
        }
    }

    /// The source keyword.
    pub(in crate::checker) fn word(self) -> &'static str {
        match self {
            MemberVis::Public => "public",
            MemberVis::Internal => "internal",
            MemberVis::Protected => "protected",
            MemberVis::Private => "private",
        }
    }

    pub(in crate::checker) fn of(mods: &[crate::ast::Modifier]) -> MemberVis {
        if mods.contains(&Modifier::Private) {
            MemberVis::Private
        } else if mods.contains(&Modifier::Protected) {
            MemberVis::Protected
        } else if mods.contains(&Modifier::Internal) {
            MemberVis::Internal
        } else {
            MemberVis::Public
        }
    }
}

impl Checker {
    /// DEC-241: validate an asymmetric-visibility declaration. The set path must EXIST (`mutable`
    /// required — an immutable member can never be assigned, so `private(set)` would gate
    /// nothing), and the set visibility may not be WIDER than the read visibility (no class could
    /// honor `private protected(set)` reads-narrower-than-writes; PHP rejects it too).
    pub(in crate::checker) fn validate_set_vis(
        &mut self,
        modifiers: &[crate::ast::Modifier],
        sv: MemberVis,
        name: &str,
        span: Span,
    ) {
        if !modifiers.contains(&Modifier::Mutable) {
            self.err_coded(
                span,
                format!(
                    "`{name}` declares a set visibility but is immutable — there is no assignment to gate"
                ),
                "E-SET-VIS-IMMUTABLE",
                Some("add `mutable`, or drop the `(set)` modifier".into()),
            );
        }
        let read = MemberVis::of(modifiers);
        // Wider = the set scope is NOT a subset of the read scope (writes escaping reads). `protected`
        // (class + subclasses in ANY package) escapes both `private` (class-only) and `internal`
        // (package-subtree — an out-of-package subclass can't read but a `protected(set)` lets it write).
        let wider = matches!(
            (read, sv),
            (MemberVis::Private, MemberVis::Protected)
                | (MemberVis::Internal, MemberVis::Protected)
        );
        if wider {
            self.err_coded(
                span,
                format!(
                    "`{name}`'s set visibility is wider than its read visibility — writes cannot be more visible than reads"
                ),
                "E-SET-VIS-WIDER",
                Some("narrow the `(set)` modifier, or widen the read visibility".into()),
            );
        }
    }
}
