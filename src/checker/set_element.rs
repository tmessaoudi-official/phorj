//! SET-ELEMENT-KIND (DEC-606 (a), ruled 2026-12-08): a `Set<T>` holds only `int`, `bool` or `string`.
//!
//! The native set is the hashable subset (`HKey`), as a map key is (`E-MAP-KEY`), and `build_set`
//! relied on the checker to keep it so, but nothing did: `Set.of([1.5d, 1.50d])` checked clean, then
//! the VM and the tree-walker stopped with `invalid set element: decimal` while PHP printed `2`.
//! A `Set<T>` is rejected in the two places one can appear: a written type (`resolve.rs`) and a call
//! whose inferred result carries one (`Set.of` over a `List<decimal>`, a generic function returning
//! `Set<T>` at a decimal). A type parameter passes there: a
//! `Set<T>` handed in holds valid elements already. What BUILDS an element or a key from a `T` needs the
//! bound `Key` (`<T: Key>`, `import Core.Bound.Key;`, DEC-691): `Set.of`, `Set.add`, `Map.set`,
//! `List.groupBy`, a map literal and `m[k] = v`.

use super::*;
use crate::native::bounds::{MAP_KEY, SET_ELEMENT};

/// The first `Set<E>` inside `ty` whose element is not `int`, `bool`, `string`, a type parameter or
/// an already-reported error.
pub(super) fn bad_set_element(ty: &Ty) -> Option<&Ty> {
    match ty {
        Ty::Set(e)
            if !matches!(
                **e,
                Ty::Int | Ty::Bool | Ty::String | Ty::Param(_) | Ty::Error
            ) =>
        {
            Some(e)
        }
        Ty::Set(e) | Ty::List(e) | Ty::FixedList(e, _) | Ty::Optional(e) => bad_set_element(e),
        Ty::Map(k, v) => bad_set_element(k).or_else(|| bad_set_element(v)),
        Ty::Tuple(xs, _) | Ty::Named(_, xs) | Ty::Union(xs) | Ty::Intersection(xs) => {
            xs.iter().find_map(bad_set_element)
        }
        _ => None,
    }
}

/// The first `Map<K, V>` inside `ty` whose key is not `int`, `bool`, `string`, a type parameter or an
/// already-reported error: the rule a map literal already enforces (`E-MAP-KEY`), applied where no
/// literal is written (`new Map<float, int>()`, a `List.groupBy` selector returning a float).
pub(super) fn bad_map_key(ty: &Ty) -> Option<&Ty> {
    match ty {
        Ty::Map(k, _)
            if !matches!(
                **k,
                Ty::Int | Ty::Bool | Ty::String | Ty::Param(_) | Ty::Error
            ) =>
        {
            Some(k)
        }
        Ty::Map(k, v) => bad_map_key(k).or_else(|| bad_map_key(v)),
        Ty::Set(e) | Ty::List(e) | Ty::FixedList(e, _) | Ty::Optional(e) => bad_map_key(e),
        Ty::Tuple(xs, _) | Ty::Named(_, xs) | Ty::Union(xs) | Ty::Intersection(xs) => {
            xs.iter().find_map(bad_map_key)
        }
        _ => None,
    }
}

impl Checker {
    /// Whether a `ty` may be a map key or a set element.
    pub(super) fn is_key(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Int | Ty::Bool | Ty::String | Ty::Error => true,
            Ty::Param(p) => self.param_is_key(p),
            _ => false,
        }
    }

    pub(super) fn param_is_key(&self, param: &str) -> bool {
        self.param_has(param, |b| b == "Key" && self.is_known_bound(b))
    }

    fn key_hint(ty: &Ty) -> Option<String> {
        match ty {
            Ty::Param(p) => Some(format!(
                "say so in its bound: `<{p}: Key>`, with `import Core.Bound.Key;`"
            )),
            _ => None,
        }
    }

    /// `E-MAP-KEY`: `ty` where a map key is built.
    pub(super) fn refuse_map_key(&mut self, ty: &Ty, span: Span) -> Ty {
        self.err_coded(
            span,
            format!("map key type must be `int`, `bool`, or `string`, found `{ty}`"),
            "E-MAP-KEY",
            Self::key_hint(ty),
        )
    }

    /// The `Key` half of `enforce_known_bound`. `false` when `bound` is no `Key` bound.
    pub(super) fn enforce_key_bound(
        &mut self,
        param: &str,
        bound: &str,
        ty: &Ty,
        span: Span,
    ) -> bool {
        let native = bound == SET_ELEMENT || bound == MAP_KEY;
        if !native && !(bound == "Key" && self.is_known_bound(bound)) {
            return false;
        }
        if self.is_key(ty) || matches!(ty, Ty::Never | Ty::Unknown) {
            return true;
        }
        if !native {
            let hint = Self::key_hint(ty)
                .unwrap_or_else(|| "a key is an `int`, a `bool` or a `string`".into());
            self.err_coded(
                span,
                format!(
                    "type argument `{ty}` for `{param}` does not satisfy the bound `: {bound}`"
                ),
                "E-BOUND-NOT-SATISFIED",
                Some(hint),
            );
        } else if !matches!(ty, Ty::Param(_)) {
            // The type of the call names the set or the map: reported there, once for a line.
        } else if bound == MAP_KEY {
            self.refuse_map_key(ty, span);
        } else {
            self.err_coded(
                span,
                format!("set element type must be `int`, `bool`, or `string`, found `{ty}`"),
                "E-SET-ELEMENT",
                Self::key_hint(ty),
            );
        }
        true
    }

    /// Report `E-MAP-KEY` at `span` when `ty` carries a map keyed by an unhashable type; one report per
    /// line, as for `E-SET-ELEMENT`.
    pub(super) fn check_map_key(&mut self, ty: &Ty, span: Span) {
        let Some(k) = bad_map_key(ty) else {
            return;
        };
        if self
            .errors
            .iter()
            .any(|d| d.code == Some("E-MAP-KEY") && d.line == span.line)
        {
            return;
        }
        let k = k.to_string();
        self.err_coded(
            span,
            format!("map key type must be `int`, `bool`, or `string`, found `{k}`"),
            "E-MAP-KEY",
            None,
        );
    }

    /// Report `E-SET-ELEMENT` at `span` when `ty` carries a set of an unhashable element; one report
    /// per line, so a nested call (`Set.union(Set.of(a), Set.of(b))`) is not named three times.
    pub(super) fn check_set_element(&mut self, ty: &Ty, span: Span) {
        let Some(e) = bad_set_element(ty) else {
            return;
        };
        // One report per line: a written `Set<decimal>` and the call on the same line are one mistake.
        // A `Span` names no file, so a second file's report on the same line number is dropped too;
        // the program still fails on the first.
        if self
            .errors
            .iter()
            .any(|d| d.code == Some("E-SET-ELEMENT") && d.line == span.line)
        {
            return;
        }
        let e = e.to_string();
        self.err_coded(
            span,
            format!("set element type must be `int`, `bool`, or `string`, found `{e}`"),
            "E-SET-ELEMENT",
            Some(
                "a `Set<T>` holds only the hashable kinds; key a `Set<string>` by an id, or use a `List<T>`"
                    .into(),
            ),
        );
    }
}
