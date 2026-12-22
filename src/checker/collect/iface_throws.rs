//! DEC-774 (a): an interface method may declare `throws`, and a class that implements it may not
//! widen it (`E-OVERRIDE-SIG`): a call through the interface accounts only for what the interface
//! declares, so an implementation that throws more would let a checked exception escape unchecked.

use super::*;

impl Checker {
    /// The signature interface `iface` gives method `m`: its own, else the first its parents give.
    pub(in crate::checker) fn iface_method_sig(&self, iface: &str, m: &str) -> Option<FnSig> {
        self.iface_method_decls(iface, m)
            .into_iter()
            .next()
            .map(|(_, sig)| sig)
    }

    /// Every declaration of method `m` a value of interface `iface` answers to: its own first, then
    /// those of the interfaces it extends. Each names the interface that declares it.
    fn iface_method_decls(&self, iface: &str, m: &str) -> Vec<(String, FnSig)> {
        let mut out = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        self.iface_method_decls_in(iface, m, &mut seen, &mut out);
        out
    }

    fn iface_method_decls_in(
        &self,
        iface: &str,
        m: &str,
        seen: &mut std::collections::BTreeSet<String>,
        out: &mut Vec<(String, FnSig)>,
    ) {
        if !seen.insert(iface.to_string()) {
            return;
        }
        let Some(info) = self.interfaces.get(iface) else {
            return;
        };
        out.extend(
            info.methods
                .get(m)
                .map(|sig| (iface.to_string(), sig.clone())),
        );
        for p in &info.extends {
            self.iface_method_decls_in(p, m, seen, out);
        }
    }

    /// Whether `iface` declares type parameters.
    fn iface_is_generic(&self, iface: &str) -> bool {
        self.interfaces
            .get(iface)
            .is_some_and(|i| !i.type_params.is_empty())
    }

    /// A value of an interface is used as any interface it extends, so a method it redeclares, or
    /// inherits from two of them, keeps one signature: the same parameters and return, and a
    /// redeclaration may not add a checked exception (INTERFACE-THROWS-ESCAPE). A generic parent is
    /// not compared: `extends` carries no type arguments to read its signature with.
    pub(in crate::checker) fn check_interface_redeclarations(
        &mut self,
        program: &crate::ast::Program,
    ) {
        for item in &program.items {
            let crate::ast::Item::Interface(i) = item else {
                continue;
            };
            for (m, _) in self.iface_flat_methods(&i.name) {
                self.check_interface_redeclaration(i, &m);
            }
        }
    }

    /// What an interface method declares to throw must implement `Error`, as for any function. A type
    /// parameter (`ThrowingIterator<T, E>`) is judged where it gets its type.
    pub(in crate::checker) fn check_interface_throw_types(
        &mut self,
        program: &crate::ast::Program,
    ) {
        for item in &program.items {
            let crate::ast::Item::Interface(i) = item else {
                continue;
            };
            for f in &i.methods {
                let sig = self
                    .interfaces
                    .get(&i.name)
                    .and_then(|info| info.methods.get(&f.name));
                let throws: Vec<Ty> = sig
                    .into_iter()
                    .flat_map(|s| s.throws.iter())
                    .filter(|t| !matches!(t, Ty::Param(_)))
                    .cloned()
                    .collect();
                self.validate_throw_types(&throws, f.span);
            }
        }
    }

    /// [`Self::check_interface_redeclarations`] for one method name; stops at its first diagnostic.
    fn check_interface_redeclaration(&mut self, i: &crate::ast::InterfaceDecl, m: &str) {
        let decls = self.iface_method_decls(&i.name, m);
        let Some(((first, sig), rest)) = decls.split_first() else {
            return;
        };
        let own = i.methods.iter().find(|f| f.name == m);
        let span = own.map_or(i.span, |f| f.span);
        for (parent, want) in rest {
            if self.iface_is_generic(parent) {
                continue;
            }
            if !Self::one_sig_conforms(sig, &(want.params.clone(), want.ret.clone())) {
                let (what, hint) = if own.is_some() {
                    (
                        format!(
                            "interface `{}` redeclares `{m}` with another signature than `{parent}`, which it extends",
                            i.name
                        ),
                        format!(
                            "give `{m}` the parameter and return types `{parent}` declares, or another name"
                        ),
                    )
                } else {
                    (
                        format!(
                            "interface `{}` gets `{m}` from both `{first}` and `{parent}`, with different signatures",
                            i.name
                        ),
                        "no class could implement both: extend one of them, or rename a method"
                            .to_string(),
                    )
                };
                self.err_coded(span, what, "E-IFACE-SIG", Some(hint));
                return;
            }
            if own.is_some() {
                let (have, want) = (std::slice::from_ref(sig), std::slice::from_ref(want));
                if !self.check_override_throws(m, span, parent, have, want) {
                    return;
                }
            }
        }
    }

    /// Refuses a conforming implementation of `iface`'s `mname` whose `throws` is wider than the
    /// interface's, after substituting the class's interface arguments (`theta`).
    pub(in crate::checker) fn check_iface_throws(
        &mut self,
        iface: &str,
        mname: &str,
        have: &[FnSig],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        for (decl, want) in self.iface_method_decls(iface, mname) {
            // A generic parent's `throws E` has no argument to be read with (`extends` carries none).
            if decl != iface && self.iface_is_generic(&decl) {
                continue;
            }
            if !self.check_iface_decl_throws(&decl, want, mname, have, theta, span) {
                return; // one diagnostic per method
            }
        }
    }

    /// [`Self::check_iface_throws`] against the one declaration `want` interface `iface` makes;
    /// returns whether it is clean.
    fn check_iface_decl_throws(
        &mut self,
        iface: &str,
        mut want: FnSig,
        mname: &str,
        have: &[FnSig],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) -> bool {
        if !theta.is_empty() {
            want.throws = want
                .throws
                .iter()
                .map(|t| crate::checker::common::apply_subst(t, theta))
                .collect();
        }
        let conforming: Vec<FnSig> = have
            .iter()
            .filter(|h| {
                let p: Vec<Ty> = want
                    .params
                    .iter()
                    .map(|t| crate::checker::common::apply_subst(t, theta))
                    .collect();
                let r = crate::checker::common::apply_subst(&want.ret, theta);
                Self::one_sig_conforms(h, &(p, r))
            })
            .cloned()
            .collect();
        conforming.is_empty()
            || self.check_override_throws(mname, span, iface, &conforming, &[want])
    }
}
