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
    pub(in crate::checker) fn iface_method_decls(
        &self,
        iface: &str,
        m: &str,
    ) -> Vec<(String, FnSig)> {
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

    /// Whether `t` names a type parameter of `iface`.
    fn iface_param_in(&self, iface: &str, t: &Ty) -> bool {
        let params = self.interfaces.get(iface).map(|i| &i.type_params);
        let theta: HashMap<String, Ty> = params
            .into_iter()
            .flatten()
            .map(|p| (p.clone(), Ty::Void))
            .collect();
        !theta.is_empty() && crate::checker::common::apply_subst(t, &theta) != *t
    }

    /// Whether `have` matches what `iface` declares as `want`, wherever the declaration names no type
    /// parameter of `iface`: `extends` takes no type arguments, so there `have` stands for any type.
    fn matches_iface_decl(&self, iface: &str, have: &FnSig, want: &FnSig) -> bool {
        let same = |a: &Ty, b: &Ty| a == b || self.iface_param_in(iface, b);
        have.params.len() == want.params.len()
            && have
                .params
                .iter()
                .zip(&want.params)
                .all(|(a, b)| same(a, b))
            && same(&have.ret, &want.ret)
    }

    /// Whether `iface`'s own `throws` names one of its type parameters, so that an interface which
    /// extends it has no argument to read it with.
    fn throws_a_type_param(&self, iface: &str, want: &FnSig) -> bool {
        want.throws.iter().any(|t| self.iface_param_in(iface, t))
    }

    /// A value of an interface is used as any interface it extends, so a method it redeclares, or
    /// inherits from two of them, keeps one signature: the same parameters and return, and a
    /// redeclaration may not add a checked exception (INTERFACE-THROWS-ESCAPE). What a generic
    /// parent declares with its type parameter is not compared: `extends` gives that no type.
    pub(in crate::checker) fn check_interface_redeclarations(
        &mut self,
        program: &crate::ast::Program,
    ) {
        for item in &program.items {
            let crate::ast::Item::Interface(i) = item else {
                continue;
            };
            for (m, (params, ret)) in self.iface_flat_methods(&i.name) {
                self.note_loose(&i.name, &m, params.iter().chain([&ret]));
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
        if own.is_some() && self.redeclares_dropped(i, m, span) {
            return;
        }
        for (parent, want) in rest {
            if !self.matches_iface_decl(parent, sig, want) {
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
            if own.is_some() && !self.throws_a_type_param(parent, want) {
                let (have, want) = (std::slice::from_ref(sig), std::slice::from_ref(want));
                if !self.check_override_throws(m, span, parent, have, want) {
                    return;
                }
            }
        }
    }

    /// Refuses a method `m` that `i` declares again although an interface it extends has it with a type
    /// parameter nobody can name: a call through that one passes any type, and no signature says so. It may
    /// return a type parameter there, which says no more.
    fn redeclares_dropped(&mut self, i: &crate::ast::InterfaceDecl, m: &str, span: Span) -> bool {
        for parent in &i.extends {
            let methods = self.iface_flat_methods(parent);
            let Some((_, (params, ret))) = methods.into_iter().find(|(name, _)| name == m) else {
                continue;
            };
            let taken = params.iter().find_map(dropped_params::dropped_in);
            let own = self.interfaces.get(&i.name).and_then(|i| i.methods.get(m));
            let given = own.is_some_and(|own| dropped_params::gives(&own.ret, &ret));
            let given = dropped_params::dropped_in(&ret).filter(|_| !given);
            if let Some(p) = taken.or(given) {
                let at = self.dropping_iface(parent, m);
                let at = at.unwrap_or_else(|| parent.clone());
                self.err_coded(
                    span,
                    format!(
                        "interface `{}` redeclares `{m}`, which `{parent}` has with `parent's {p}`",
                        i.name
                    ),
                    "E-IFACE-SIG",
                    Some(format!(
                        "nothing here can name that `{p}`: declare it in `{at}` and in each interface from there to this one, or give `{m}` another name"
                    )),
                );
                return true;
            }
        }
        false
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
        for (decl, mut want) in self.iface_method_decls(iface, mname) {
            if decl != iface && self.throws_a_type_param(&decl, &want) {
                continue;
            }
            dropped_params::drop_in_sig(&mut want, &self.kept_params(iface, &decl));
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
