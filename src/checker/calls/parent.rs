//! Call checking — `parent.m(…)`, `parent(A).m(…)` and `parent.constructor(…)`.

use super::*;
use crate::checker::dropped_params::{drop_in, drop_in_sig, dropped_in};

impl Checker {
    /// Check a `parent`/super dispatch call (M-RT super/parent). Validates the context (an instance
    /// method/constructor body), resolves the concrete `(declaring_class, method)` via the shared
    /// `ast::resolve_parent_method`, type-checks the arguments against the resolved method's signature,
    /// and returns its return type. The error codes mirror the resolver's failure kinds.
    pub(in crate::checker) fn check_parent_call(
        &mut self,
        ancestor: Option<&str>,
        method: &str,
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Ty {
        // B1b: consume the statement-position flag set by `check_stmt` (a `parent.constructor(…)` is
        // valid only as a bare statement — see `check_parent_ctor_call`). Taken before anything else so
        // a nested `parent.constructor(…)` inside an argument sees it cleared.
        let stmt_ok = std::mem::take(&mut self.parent_ctor_ok);
        // `parent.m(…)?` collects the method's throws; a call among the arguments does not.
        let skip = std::mem::take(&mut self.skip_throws_discharge);
        // `parent` is valid only inside an instance method/constructor body.
        let Some(lexical) = self.cur_class.clone() else {
            for a in args {
                self.check_expr(a); // type args anyway, so nested errors surface
            }
            return self.err_coded(
                span,
                "`parent` is only valid inside an instance method or constructor".to_string(),
                "E-PARENT-OUTSIDE-METHOD",
                Some("`parent.m(…)` dispatches to an inherited method; there is no parent outside a method body".into()),
            );
        };
        if self.in_static_method || self.in_static_init || self.in_field_init {
            for a in args {
                self.check_expr(a);
            }
            return self.err_coded(
                span,
                "`parent` is not available here — a static method, static initializer, or field initializer has no instance".to_string(),
                "E-PARENT-OUTSIDE-METHOD",
                Some("use `parent` only inside an instance method or constructor body".into()),
            );
        }
        // B1b: parent-constructor forwarding (`parent.constructor(…)`) is a distinct, statement-only
        // form — front-end-inlined into the existing instance, never a runtime method dispatch.
        if method == "constructor" {
            return self.check_parent_ctor_call(&lexical, ancestor, args, span, stmt_ok);
        }
        // Type the arguments, so nested errors surface and the method overload is selected by them.
        let arg_tys: Vec<Ty> = args.iter().map(|a| self.check_expr(a)).collect();
        // A parent's private method may hold an internal name: find it, so it is refused as private.
        let sources = match ancestor {
            Some(a) => vec![a.to_string()],
            None => self
                .parent_parents
                .get(&lexical)
                .cloned()
                .unwrap_or_default(),
        };
        let method = &*sources
            .iter()
            .map(|p| self.member_key(MemberKind::Method, p, method, span))
            .find(|k| k != method)
            .filter(|_| {
                !sources.iter().any(|p| {
                    self.parent_origins
                        .contains_key(&(p.clone(), method.to_string()))
                })
            })
            .unwrap_or_else(|| method.to_string());
        let (decl, m) = match crate::ast::resolve_parent_method(
            &self.parent_parents,
            &self.parent_mro,
            &self.parent_origins,
            &lexical,
            ancestor,
            method,
        ) {
            Ok(t) => t,
            Err(e) => {
                use crate::ast::ParentResolveError as PE;
                let (msg, code, hint): (String, &str, String) = match e {
                    PE::NoParent => (
                        format!("`{lexical}` has no parent class, so `parent` has nothing to dispatch to"),
                        "E-PARENT-NO-PARENT",
                        "add an `extends` parent, or remove the `parent` call".into(),
                    ),
                    PE::NotAncestor => (
                        format!("`{}` is not an ancestor of `{lexical}`", ancestor.unwrap_or("")),
                        "E-PARENT-NOT-ANCESTOR",
                        "name a class this one transitively extends".into(),
                    ),
                    PE::NoMethod => (
                        format!("no ancestor of `{lexical}` declares a method `{method}`"),
                        "E-PARENT-NO-METHOD",
                        "check the method name, or the ancestor in `parent(A).m()`".into(),
                    ),
                    PE::Ambiguous => (
                        format!("`parent.{method}()` is ambiguous in `{lexical}` — two parents declare `{method}`"),
                        "E-PARENT-AMBIGUOUS",
                        format!("qualify the ancestor: `parent(SomeParent).{method}(…)`"),
                    ),
                };
                return self.err_coded(span, msg, code, Some(hint));
            }
        };
        // The resolved method's visibility, as at an ordinary call site (PARENT-CALL-SKIPS-VISIBILITY).
        // The parent the call resolved through records who owns the method: a trait's method belongs to
        // the class that `use`s it, so a `protected` one is reachable from that class's children.
        let target = (decl.clone(), m.clone());
        let through = match ancestor {
            Some(a) => vec![a.to_string()],
            None => self
                .parent_parents
                .get(&lexical)
                .cloned()
                .unwrap_or_default(),
        };
        let through: Vec<String> = through
            .into_iter()
            .filter(|p| self.parent_origins.get(&(p.clone(), method.to_string())) == Some(&target))
            .collect();
        let v = through
            .iter()
            .map(|p| (p, method))
            .chain([(&decl, m.as_str())])
            .find_map(|(c, n)| self.classes.get(c)?.method_vis.get(n).cloned());
        // Type against the resolved method's signature (the declaring class declares `m`); the argument
        // types choose among an overloaded one's.
        let Some(mut sigs) = self
            .classes
            .get(&decl)
            .and_then(|c| c.methods.get(&m))
            .cloned()
        else {
            return self.err(
                span,
                format!("internal: resolved parent method `{decl}.{m}` has no signature"),
            );
        };
        let both = self.kept_params(&lexical, &decl);
        for sig in &mut sigs {
            drop_in_sig(sig, &both);
        }
        if sigs.len() < 2 {
            self.enforce_member_vis(v.clone(), method, span, false);
        }
        let sets: Vec<&[Ty]> = sigs.iter().map(|s| s.params.as_slice()).collect();
        let none = |got: &str| {
            (
                format!("no overload of `{decl}.{m}` accepts arguments `({got})`"),
                "the argument types must match the parent method's parameters",
            )
        };
        // A generic parent method (never one of several: `E-OVERLOAD-GENERIC`) binds its parameters here,
        // as at an ordinary call; without that only a type parameter of the same NAME passed, whatever
        // its bound.
        // One of the parent's that this class declares too is settled by the instance (DEC-914).
        let both = both.into_iter();
        let mut theta = both.map(|p| (p.clone(), Ty::Param(p))).collect();
        let fits = |this: &Self, s: &FnSig, theta: &mut HashMap<String, Ty>| {
            s.params.len() == arg_tys.len()
                && s.params
                    .iter()
                    .zip(&arg_tys)
                    .all(|(p, a)| this.unify(p, a, theta))
                && s.params
                    .iter()
                    .zip(&arg_tys)
                    .all(|(p, a)| this.fits_final(p, a, theta))
        };
        let picked = match &sigs[..] {
            [one] if !one.type_params.is_empty() && fits(self, one, &mut theta) => Some(0),
            _ => self.pick_at_call(method, &sets, &arg_tys, none, span),
        };
        let Some(i) = picked else {
            return Ty::Error;
        };
        // What this class cannot name is bound by each call too (DEC-882); `pick_at_call` saw that it fits.
        if sigs[i].params.iter().any(|p| dropped_in(p).is_some()) {
            fits(self, &sigs[i], &mut theta);
        }
        let sig = &sigs[i];
        for ((arg, param), at) in args.iter().zip(&sig.params).zip(&arg_tys) {
            self.record_void_callback(arg, param, at);
        }
        if sigs.len() > 1 {
            let own = self
                .classes
                .get(&decl)
                .and_then(|c| c.method_overload_vis.get(&m)?.get(i).copied());
            let v = v.map(|(set, owner)| (own.unwrap_or(set), owner));
            self.enforce_member_vis(v, method, span, false);
            if !self.is_return_overload_method(&decl, &m) {
                self.choose_parent_method(method, &through, sig, span);
            }
        }
        for e in &sig.throws {
            self.route_call_throw(skip, method, e, span);
        }
        self.enforce_bounds(&sig.type_param_bounds, &theta, span);
        self.record_order_call(&sig.type_param_bounds, &theta, span);
        self.record_parent_call(&decl, &m, &theta, span);
        apply_subst(&sig.ret, &theta)
    }

    /// Check a `parent.constructor(args)` forwarding call (B1b). Valid only as a
    /// bare statement inside a constructor body; forwards to the resolved parent's *effective*
    /// constructor (its params, promotions, field initializers, body), which the front-end
    /// `inline_parent_ctors` pass later lowers to calls on the existing instance. Returns `Ty::Empty` (a
    /// constructor produces no value). Errors mirror the resolution failures + the position guards.
    pub(in crate::checker) fn check_parent_ctor_call(
        &mut self,
        lexical: &str,
        ancestor: Option<&str>,
        args: &[crate::ast::Expr],
        span: Span,
        stmt_ok: bool,
    ) -> Ty {
        // Type the args on every error path so nested errors still surface.
        macro_rules! cascade {
            () => {
                for a in args {
                    self.check_expr(a);
                }
            };
        }
        if !self.in_constructor {
            cascade!();
            return self.err_coded(
                span,
                "`parent.constructor(…)` may be called only inside a constructor body".to_string(),
                "E-PARENT-CTOR-OUTSIDE",
                Some(
                    "forward to the parent constructor from inside this class's `constructor(…)` body"
                        .into(),
                ),
            );
        }
        if !stmt_ok {
            cascade!();
            return self.err_coded(
                span,
                "`parent.constructor(…)` must be a bare statement, not a value".to_string(),
                "E-PARENT-CTOR-STMT",
                Some(
                    "write `parent.constructor(…);` as its own statement; it produces no value"
                        .into(),
                ),
            );
        }
        // Resolve the target parent class: the single direct parent, or the named ancestor.
        let parents = self
            .parent_parents
            .get(lexical)
            .cloned()
            .unwrap_or_default();
        let target: String = match ancestor {
            None => match parents.as_slice() {
                [] => {
                    cascade!();
                    return self.err_coded(
                        span,
                        format!("`{lexical}` has no parent class, so `parent.constructor(…)` has nothing to forward to"),
                        "E-PARENT-NO-PARENT",
                        Some("add an `extends` parent, or remove the `parent.constructor(…)` call".into()),
                    );
                }
                [p] => p.clone(),
                _ => {
                    cascade!();
                    return self.err_coded(
                        span,
                        format!("`parent.constructor(…)` under multiple inheritance is not yet supported (`{lexical}` has {} parents)", parents.len()),
                        "E-PARENT-CTOR-MI",
                        Some("multiple-inheritance constructor forwarding (one `parent(P).constructor(…)` per parent) lands in a follow-up".into()),
                    );
                }
            },
            Some(a) => {
                let is_anc = self
                    .parent_mro
                    .get(lexical)
                    .is_some_and(|mro| mro.iter().any(|c| c == a));
                if !is_anc {
                    cascade!();
                    return self.err_coded(
                        span,
                        format!("`{a}` is not an ancestor of `{lexical}`"),
                        "E-PARENT-NOT-ANCESTOR",
                        Some("name a class this one transitively extends".into()),
                    );
                }
                a.to_string()
            }
        };
        // The parent's constructor visibility, as at `new` (PARENT-CTOR-CALL-SKIPS-VISIBILITY).
        self.enforce_ctor_vis(&target, span);
        // Validate the arguments against the resolved parent's effective constructor parameter types
        // (`info.ctor` — own or inherited). A ctor-less parent has an empty param list, so a zero-arg
        // forward is accepted (and lowers to an empty block); any args then fail the arity check.
        let parent_ctor = self
            .classes
            .get(&target)
            .map(|i| i.ctor.clone())
            .unwrap_or_default();
        let kept = self.kept_params(lexical, &target);
        let known = |p: &str| kept.iter().any(|k| k == p);
        let parent_ctor: Vec<Ty> = parent_ctor.iter().map(|t| drop_in(t, &known)).collect();
        self.check_args(&target, &parent_ctor, args, span);
        self.reified_operands.heirs.forwards.insert(span.start);
        self.record_parent_call(&target, "", &HashMap::new(), span);
        self.note_receiver(&target, span);
        self.record_above(&target, lexical, &HashMap::new(), span);
        Ty::Empty
    }
}
