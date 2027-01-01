//! Which overload a call runs (DEC-824): the most specific one its arguments' types fit, chosen here
//! once for every call form. The call then names it (`ast::keyed_name`), so no backend chooses again.
//! Visibility, `throws` and the result are those of the chosen one (DEC-820).

use super::overloads::{own_name, settled};
use super::*;
use crate::ast::{iface_key, keyed_name, private_name, source_name, split_key};
use crate::checker::dropped_params::{as_declared, drop_in_sig, dropped_in, named_in};
use crate::checker::MemberVis;
use std::borrow::Cow;

/// One callable signature of a method, seen from the receiver (its class type parameters replaced).
#[derive(Clone)]
pub(in crate::checker) struct MethodSig {
    pub(in crate::checker) params: Vec<Ty>,
    pub(in crate::checker) ret: Ty,
    pub(in crate::checker) throws: Vec<Ty>,
    pub(in crate::checker) defaults: Vec<Option<crate::ast::Expr>>,
    /// Resolves named arguments (DEC-297); empty when the receiver is typed by an interface.
    pub(in crate::checker) param_names: Vec<String>,
    /// Who may call it, and the class that holds it; `None` for an interface's method.
    pub(in crate::checker) vis: Option<(MemberVis, String)>,
    /// The type the signature was found on.
    pub(super) on: String,
    /// The signature as declared.
    pub(in crate::checker) declared: Vec<Ty>,
    decl: Option<DeclAt>,
    is_static: bool,
    generic: bool,
    /// The type parameters of the code around the call, which the receiver's type arguments brought in.
    pub(in crate::checker) settled: Vec<String>,
}

/// What [`Checker::pick_member`] found.
pub(in crate::checker) enum Pick {
    One(usize),
    None,
    /// Several fit and none is the most specific.
    Tie(Vec<usize>),
}

/// The calls that chose a signature a subclass may answer: `(type, name, key)` to the signature,
/// and its declaration when it is a class's private one, which no subclass answers.
pub(in crate::checker) type UsedKeys =
    std::collections::BTreeMap<(String, String, String), (Vec<Ty>, Option<DeclAt>)>;
/// `(class, keyed name)` to the declaration it runs.
pub(in crate::checker) type Answers = std::collections::BTreeMap<(String, String), DeclAt>;

impl Checker {
    /// The signatures of `name` on the class or interface `ty`, with `theta` applied.
    pub(in crate::checker) fn member_sigs(
        &self,
        ty: &str,
        name: &str,
        theta: &HashMap<String, Ty>,
    ) -> Option<Vec<MethodSig>> {
        let settled = settled(theta);
        let view = |s: &FnSig, vis| {
            // The method's own `U` beside a `U` of the code around: two type parameters.
            let own = s.type_params.iter().filter(|p| settled.contains(p));
            let mut theta = Cow::Borrowed(theta);
            for p in own {
                let is = Ty::Param(own_name(p, &settled).into_owned());
                theta.to_mut().insert(p.clone(), is);
            }
            MethodSig {
                params: s.params.iter().map(|p| apply_subst(p, &theta)).collect(),
                ret: apply_subst(&s.ret, &theta),
                throws: s.throws.iter().map(|t| apply_subst(t, &theta)).collect(),
                defaults: s.defaults.clone(),
                param_names: s.param_names.clone(),
                vis,
                on: ty.to_string(),
                declared: s.params.clone(),
                decl: s.decl.clone(),
                is_static: s.is_static,
                generic: !s.type_params.is_empty(),
                settled: settled.clone(),
            }
        };
        if let Some(info) = self.classes.get(ty) {
            let owner = info.method_vis.get(name);
            let each = info.method_overload_vis.get(name);
            let sigs = info.methods.get(name)?;
            return Some(
                sigs.iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let vis = owner.map(|(set, o)| {
                            let own = each.and_then(|v| v.get(i).copied());
                            (own.unwrap_or(*set), o.clone())
                        });
                        view(s, vis)
                    })
                    .collect(),
            );
        }
        if !self.interfaces.contains_key(ty) {
            return None;
        }
        // DEC-774 (a): a call through an interface answers for the interface's own `throws`.
        let decl = self.iface_method_decls(ty, name).into_iter().next();
        let (_, (params, ret)) = self
            .iface_flat_methods(ty)
            .into_iter()
            .find(|(m, _)| m == name)?;
        let (owner, throws) = decl.map(|(i, s)| (i, s.throws)).unwrap_or_default();
        let mut sig = FnSig {
            defaults: vec![None; params.len()],
            params,
            ret,
            type_params: Vec::new(),
            type_param_bounds: Vec::new(),
            throws,
            is_static: false,
            variadic: false,
            param_names: Vec::new(),
            deprecated: None,
            private_window: None,
            decl: None,
        };
        drop_in_sig(&mut sig, &self.kept_params(ty, &owner));
        let mut sig = view(&sig, None);
        sig.on = ty.to_string();
        Some(vec![sig])
    }

    /// The most specific of `sets` whose parameters take `args`: one that fits wherever another that
    /// fits does.
    pub(in crate::checker) fn pick_member(&self, sets: &[&[Ty]], args: &[Ty]) -> Pick {
        let into = |from: &[Ty], to: &[Ty]| {
            let all = |fits: &mut dyn FnMut(&Ty, &Ty) -> bool| {
                from.iter().zip(to).all(|(a, p)| fits(p, a))
            };
            if from.len() != to.len() {
                return false;
            }
            if to.iter().all(|p| dropped_in(p).is_none()) {
                return all(&mut |p, a| self.ty_assignable(a, p));
            }
            // A call binds a parent's type parameter that nothing names here (DEC-882), and no other.
            let named = to.iter().flat_map(named_in);
            let mut theta = named.map(|p| (p.clone(), Ty::Param(p))).collect();
            all(&mut |p, a| self.unify(p, a, &mut theta))
                && all(&mut |p, a| self.fits_final(p, a, &theta))
        };
        let fits: Vec<usize> = (0..sets.len()).filter(|&i| into(args, sets[i])).collect();
        let Some(&first) = fits.first() else {
            return Pick::None;
        };
        // An argument already in error fits everything: no second message.
        if args.iter().any(ty_has_error) {
            return Pick::One(first);
        }
        let below = |i: usize, j: usize| into(sets[i], sets[j]);
        if let Some(&best) = fits.iter().find(|&&i| fits.iter().all(|&j| below(i, j))) {
            return Pick::One(best);
        }
        let beaten = |i: usize| fits.iter().any(|&j| below(j, i) && !below(i, j));
        Pick::Tie(fits.iter().copied().filter(|&i| !beaten(i)).collect())
    }

    /// [`Self::pick_member`] at a call. `none` is the message when nothing fits; `name` the called one.
    pub(in crate::checker) fn pick_at_call(
        &mut self,
        name: &str,
        sets: &[&[Ty]],
        args: &[Ty],
        none: impl FnOnce(&str) -> (String, &'static str),
        span: Span,
    ) -> Option<usize> {
        let show = |ts: &[Ty]| {
            let shown: Vec<String> = ts.iter().map(ToString::to_string).collect();
            shown.join(", ")
        };
        match self.pick_member(sets, args) {
            Pick::One(i) => Some(i),
            Pick::None => {
                let (msg, hint) = none(&show(args));
                self.err_coded(span, msg, "E-OVERLOAD-NO-MATCH", Some(hint.into()));
                None
            }
            Pick::Tie(among) => {
                let shown: Vec<String> = among
                    .iter()
                    .map(|&i| format!("`{name}({})`", show(sets[i])))
                    .collect();
                self.err_coded(
                    span,
                    format!(
                        "this call fits {}, and none of them is more specific than the others",
                        shown.join(" and ")
                    ),
                    "E-OVERLOAD-AMBIGUOUS",
                    Some(format!(
                        "store an argument in a variable whose type only one of them takes, or add `{name}({})`",
                        show(args)
                    )),
                );
                None
            }
        }
    }

    /// Record that the free-function call at `span` runs `sig`, chosen among several.
    pub(in crate::checker) fn choose_function(&mut self, name: &str, sig: &FnSig, span: Span) {
        if let Some(decl) = sig.decl.clone() {
            let called = keyed_name(name, &sig_key("", &sig.params, Some(&decl)));
            self.answers.insert((String::new(), called.clone()), decl);
            self.name_call(name, called, span);
        }
    }

    /// Record that the method call at `span` runs `sig`: one member of a set, or a method a subclass
    /// answers with a set. Any other call keeps its plain name.
    pub(in crate::checker) fn choose_method(
        &mut self,
        name: &str,
        sig: &MethodSig,
        among: usize,
        span: Span,
    ) {
        if let Some(called) = self.chosen_name(name, sig, among) {
            self.name_call(name, called, span);
        }
    }

    /// The name [`Self::choose_method`] writes, with its answers recorded.
    pub(in crate::checker) fn chosen_name(
        &mut self,
        name: &str,
        sig: &MethodSig,
        among: usize,
    ) -> Option<String> {
        if sig.generic || sig.declared.iter().any(ty_has_error) {
            return None;
        }
        let key = sig_key(&sig.on, &sig.declared, sig.decl.as_ref());
        if sig.is_static {
            if among < 2 {
                return None;
            }
            let called = keyed_name(name, &key);
            self.answers
                .insert((sig.on.clone(), called.clone()), sig.decl.clone()?);
            self.answer_trait_static(sig, name, &called);
            return Some(called);
        }
        let by_iface = self.interfaces.contains_key(&sig.on);
        if !by_iface && sig.decl.is_none() {
            return None; // a foreign PHP method
        }
        if among < 2 && !self.set_in_family(&sig.on, name) {
            return None;
        }
        let key = if by_iface { iface_key(&key) } else { key };
        // A private member of a set with visible ones: the set keeps its name, since a subclass
        // overrides the visible ones, and this one is called by the name of the class that holds it.
        let own = match &sig.vis {
            Some((MemberVis::Private, owner)) if *owner == sig.on && self.mixes(&sig.on, name) => {
                sig.decl.clone()
            }
            _ => None,
        };
        let name = match own {
            Some(_) => private_name(name, &sig.on),
            None => name.to_string(),
        };
        let called = keyed_name(&name, &key);
        self.used_keys
            .insert((sig.on.clone(), name, key), (sig.declared.clone(), own));
        Some(called)
    }

    /// Whether the overloads `name` of class `on` are private in part.
    fn mixes(&self, on: &str, name: &str) -> bool {
        let info = self.classes.get(on);
        info.is_some_and(|i| {
            i.method_overload_vis
                .get(name)
                .is_some_and(|v| v.iter().any(|v| *v != MemberVis::Private))
                && !self.trait_users.contains_key(on)
        })
    }

    /// Record that `parent.name(…)` at `span` runs `sig`, looked up in any of `parents`.
    pub(in crate::checker) fn choose_parent_method(
        &mut self,
        name: &str,
        parents: &[String],
        sig: &FnSig,
        span: Span,
    ) {
        if let Some(decl) = sig.decl.clone() {
            let called = keyed_name(name, &sig_key("", &sig.params, Some(&decl)));
            for p in parents {
                self.answers
                    .insert((p.clone(), called.clone()), decl.clone());
            }
            self.name_call(name, called, span);
        }
    }

    /// Note the name `called` for the call at `span`, written there as the source name of `name`.
    fn name_call(&mut self, name: &str, called: String, span: Span) {
        let source = (span.start, source_name(name).to_string());
        let renamed = |n: &String| split_key(n).0 == name;
        let at = if self.private_uses.get(&source).is_some_and(renamed) {
            source
        } else {
            (span.start, name.to_string())
        };
        if let Some(old) = self.private_uses.insert(at, called.clone()) {
            if old != name && old != called {
                self.err(
                    span,
                    format!("internal: this call was read as both `{old}` and `{called}`"),
                );
            }
        }
    }

    /// The classes a value of type `on` may have; for a trait, the classes its bodies may run on.
    fn family(&self, on: &str) -> Vec<String> {
        let users = self.trait_users.get(on).map_or(&[][..], Vec::as_slice);
        let mut out: Vec<String> = self
            .classes
            .keys()
            .filter(|c| self.is_subtype(c, on) || users.iter().any(|u| self.is_subtype(c, u)))
            .cloned()
            .collect();
        out.sort();
        out
    }

    /// Whether a class a value of type `on` may have holds several methods `name`.
    fn set_in_family(&self, on: &str, name: &str) -> bool {
        let is_set = |c: &str| {
            self.classes.get(c).is_some_and(|i| {
                i.methods
                    .get(name)
                    .is_some_and(|s| s.len() > 1 && !self.is_return_overload_method(c, name))
            })
        };
        self.classes.keys().any(|c| is_set(c)) && self.family(on).iter().any(|c| is_set(c))
    }

    /// For every signature a call chose, the method each class of the family answers it with: the one
    /// its own table picks for the signature's types.
    pub(in crate::checker) fn answer_used_keys(&mut self) {
        let used = std::mem::take(&mut self.used_keys);
        for ((on, name, key), (params, own)) in used {
            if let Some(decl) = own {
                let called = keyed_name(&name, &key);
                for class in self.family(&on) {
                    self.answers.insert((class, called.clone()), decl.clone());
                }
                continue;
            }
            let on_vis = self.classes.get(&on).and_then(|i| i.method_vis.get(&name));
            let private =
                on_vis.is_some_and(|(v, _)| *v == MemberVis::Private) && !self.mixes(&on, &name);
            for class in self.family(&on) {
                let theta = self.iface_view(&class, &on);
                // A subclass may have dropped a type parameter the signature still names, or the reverse.
                let declared = |ts: &[Ty]| -> Vec<Ty> { ts.iter().map(as_declared).collect() };
                let args: Vec<Ty> = params.iter().map(|p| apply_subst(p, &theta)).collect();
                let args = declared(&args);
                let info = &self.classes[&class];
                // In a trait copy the trait's private method has the class's own internal name, and
                // a class holds one for itself and one for each ancestor that uses the trait.
                let copies = info
                    .methods
                    .keys()
                    .filter(|n| **n != name && source_name(n) == source_name(&name));
                let plain = info.methods.contains_key(&name)
                    && (!private
                        || info
                            .method_vis
                            .get(&name)
                            .is_some_and(|(v, _)| *v == MemberVis::Private));
                let names: Vec<String> = match (plain, private) {
                    (true, false) => vec![name.clone()],
                    (true, true) => copies.chain([&name]).cloned().collect(),
                    (false, true) => copies.cloned().collect(),
                    // An abstract class may not say it yet.
                    (false, false) => copies.min().into_iter().cloned().collect(),
                };
                for held in names {
                    let set = &self.classes[&class].methods[&held];
                    let sets: Vec<Vec<Ty>> = set.iter().map(|s| declared(&s.params)).collect();
                    let sets: Vec<&[Ty]> = sets.iter().map(Vec::as_slice).collect();
                    match self.pick_member(&sets, &args) {
                        Pick::One(i) => {
                            if let Some(decl) = set[i].decl.clone() {
                                let called = keyed_name(&held, &key);
                                self.answers.insert((class.clone(), called), decl);
                            }
                        }
                        Pick::None | Pick::Tie(_) => {
                            let msg = format!("internal: `{class}` does not answer `{held}{key}`");
                            self.err(
                                Span {
                                    start: 0,
                                    len: 0,
                                    line: 1,
                                    col: 1,
                                },
                                msg,
                            );
                        }
                    }
                }
            }
        }
    }

    /// The arguments `class` (or the ancestor that says so) gives the generic interface `iface`.
    fn iface_view(&self, class: &str, iface: &str) -> HashMap<String, Ty> {
        let Some(info) = self.interfaces.get(iface) else {
            return HashMap::new();
        };
        let args = std::iter::once(class)
            .chain(
                self.class_supertypes
                    .get(class)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            )
            .find_map(|c| self.classes.get(c)?.iface_args.get(iface));
        info.type_params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let arg = args.and_then(|a| a.get(i)).cloned();
                (p.clone(), arg.unwrap_or(Ty::Error))
            })
            .collect()
    }
}

/// The key of a signature: its parameter types. One that names a type parameter also names the type
/// that declares it, since two types may each have a `T`.
fn sig_key(on: &str, params: &[Ty], decl: Option<&DeclAt>) -> String {
    let types: Vec<String> = params.iter().map(|t| t.to_string()).collect();
    let types = types.join(", ");
    if params.iter().any(ty_has_param) {
        let holder = decl.map_or(on, |(owner, _)| owner.as_str());
        format!("{holder}({types})")
    } else {
        format!("({types})")
    }
}
