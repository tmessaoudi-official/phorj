//! A parent's type parameter that a class or an interface does not declare.
//!
//! `class Plain extends Cell {}` says nothing of the `T` of `Cell<T>`: what it inherits has a type nobody
//! knows. Left as `T` it was the `T` of whatever generic code used it, which took the value for one of its
//! own. So it gets a name no program can write where the member passes to the class that drops it. Each call
//! still binds it for itself (DEC-882).

use super::common::subst_or;
use super::*;
use crate::types::DROPPED_MARK;

/// The name of the dropped type parameter `p`.
pub(super) fn dropped_name(p: &str) -> String {
    format!("{p}{DROPPED_MARK}")
}

/// The name its class gives the type parameter `p`.
pub(super) fn declared_name(p: &str) -> &str {
    p.trim_end_matches(DROPPED_MARK)
}

/// `ty` where only the type parameters `kept` are known.
pub(super) fn drop_in(ty: &Ty, kept: &dyn Fn(&str) -> bool) -> Ty {
    subst_or(ty, &HashMap::new(), &|p| {
        let same = p.ends_with(DROPPED_MARK) || kept(p);
        Ty::Param(if same { p.into() } else { dropped_name(p) })
    })
}

/// `ty` with the type parameters under the names their class gives them.
pub(super) fn as_declared(ty: &Ty) -> Ty {
    subst_or(ty, &HashMap::new(), &|p| Ty::Param(declared_name(p).into()))
}

/// The dropped type parameter `ty` names first, as its class declares it.
pub(super) fn dropped_in(ty: &Ty) -> Option<String> {
    let found = std::cell::RefCell::new(None);
    ty.any(&|t| match t {
        Ty::Param(p) => p.strip_suffix(DROPPED_MARK).is_some_and(|p| {
            *found.borrow_mut() = Some(p.to_string());
            true
        }),
        _ => false,
    });
    found.into_inner()
}

/// The type parameters in `ty` that the code around can name.
pub(super) fn named_in(ty: &Ty) -> Vec<String> {
    let found = std::cell::RefCell::new(Vec::new());
    ty.any(&|t| {
        if let Ty::Param(p) = t {
            if !p.ends_with(DROPPED_MARK) {
                found.borrow_mut().push(p.clone());
            }
        }
        false
    });
    found.into_inner()
}

/// Whether a method that returns `have` gives what one declared to return `want` does, where `want` may
/// be or hold a dropped type parameter: one that is a type parameter here too, which says no more of it. An
/// object or a function of one takes values too, so there the type is the same.
pub(super) fn gives(have: &Ty, want: &Ty) -> bool {
    let all =
        |xs: &[Ty], ys: &[Ty]| xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| gives(x, y));
    have == want
        || match (have, want) {
            (Ty::Param(_), Ty::Param(p)) => p.ends_with(DROPPED_MARK),
            (Ty::List(x), Ty::List(y))
            | (Ty::Set(x), Ty::Set(y))
            | (Ty::Optional(x), Ty::Optional(y)) => gives(x, y),
            (Ty::Map(k, v), Ty::Map(l, w)) => gives(k, l) && gives(v, w),
            (Ty::Tuple(xs, n), Ty::Tuple(ys, m)) => n == m && all(xs, ys),
            _ => false,
        }
}

/// The hint where the type parameter `p` needs the bound `bound`.
pub(super) fn bound_hint(p: &str, bound: &str) -> String {
    let (name, place) = match p.strip_suffix(DROPPED_MARK) {
        Some(p) => (
            p,
            "declare it in the class that inherits it, with its bound",
        ),
        None => (p, "say so in its bound"),
    };
    format!("{place}: `<{name}: {bound}>`, with `import Core.Bound.{bound};`")
}

/// The hint for an override of a method of `anc` that would have to write one of `types`, where that is a
/// parent's type parameter it cannot name.
pub(super) fn unnamed(anc: &str, types: &[Ty]) -> Option<String> {
    let p = types.iter().find_map(dropped_in)?;
    Some(format!(
        "nothing here can name the `{p}` of its parent: declare `{p}` in each class from there down to `{anc}`, and here"
    ))
}

/// The signature `sig` where only the type parameters `kept`, and those it declares itself, are known.
pub(super) fn drop_in_sig(sig: &mut FnSig, kept: &[String]) {
    if sig.is_static {
        return; // no instance: each call binds what it says
    }
    let own = std::mem::take(&mut sig.type_params);
    let known = |p: &str| kept.iter().chain(&own).any(|k| k == p);
    for ty in sig.params.iter_mut().chain(&mut sig.throws) {
        *ty = drop_in(ty, &known);
    }
    sig.ret = drop_in(&sig.ret, &known);
    sig.type_params = own;
}

impl ClassInfo {
    /// The members as a class that declares the type parameters `kept` inherits them.
    pub(super) fn drop_params(&mut self, kept: &[String]) {
        if self.type_params.iter().all(|p| kept.contains(p)) {
            return;
        }
        let known = |p: &str| kept.iter().any(|k| k == p);
        let hooks = self.hooks.values_mut().map(|h| &mut h.ty);
        let fields = self.fields.values_mut().chain(&mut self.ctor);
        for ty in fields.chain(&mut self.ctor_throws).chain(hooks) {
            *ty = drop_in(ty, &known);
        }
        for sig in self.methods.values_mut().flatten() {
            drop_in_sig(sig, kept);
        }
    }
}

impl Checker {
    /// The type parameters of `owner` that a member of it still has in `from`, a class or an interface
    /// that extends it: every one between declares them.
    pub(super) fn kept_params(&self, from: &str, owner: &str) -> Vec<String> {
        let params = |n: &str| {
            let class = self.classes.get(n).map(|c| &c.type_params);
            class.or_else(|| self.interfaces.get(n).map(|i| &i.type_params))
        };
        let mut kept = params(owner).cloned().unwrap_or_default();
        if kept.is_empty() {
            return kept;
        }
        let between = |n: &&String| self.is_subtype(from, n) && self.is_subtype(n, owner);
        let classes = self.classes.keys().filter(between);
        for n in classes.chain(self.interfaces.keys().filter(between)) {
            kept.retain(|p| params(n).is_some_and(|own| own.contains(p)));
        }
        kept
    }
}
