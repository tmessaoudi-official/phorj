//! Transpiler — the operand kind of a member or a payload read off a generic instantiation
//! (GENERIC-OPERAND-CHECKED-ARITH), and the annotation-to-kind map it substitutes into.
//!
//! Generic parameters are erased before the transpiler runs, but `erase_generics` keeps each erased
//! class, enum or interface parameter's POSITION in its declaring type (`Type::Erased(_, Some(i))`).
//! A read off `Holder<int>` therefore takes the kind of type argument `i` (`h.v * 4` is int
//! arithmetic, `__phorj_checked_mul`), and so does a member typed with the parameter inside another
//! type (`List<T>`, `T?`). Untyped, `+ - *` took PHP's bare operator: an int past i64 printed a float
//! where both native legs fault, and a `decimal` payload's `k + 1` became a float.
//!
//! The position is the DECLARING type's own, so it is used only when the receiver is an instantiation
//! of that very type: a member is looked up among the head class's OWN members, never its parents'
//! (`extends Holder<B>` does not parse, so a parent's positions mean nothing for a subclass), and a
//! payload only when the scrutinee's head is the variant's own enum (a program's `enum R<E, T>` puts
//! `T` second; `?` is duck-typed, DEC-329.3).

use super::*;

/// Map a (post-checker, resolved) type annotation to its scalar [`OpKind`], with an erased declaring
/// type parameter `Type::Erased(_, Some(i))` taking `args[i]` (`Other` when `args` has none — every
/// non-generic caller passes `&[]`). Non-scalars (classes, `void`, optionals, …) are not arithmetic or
/// display operands; the helper fallback covers any that slip through.
pub(super) fn kind_of_type_in(ty: &Type, args: &[OpKind]) -> OpKind {
    let sub = |t: &Type| kind_of_type_in(t, args);
    match ty {
        Type::Named {
            name, args: targs, ..
        } => match name.as_str() {
            "int" => OpKind::Int,
            "float" => OpKind::Float,
            "decimal" => OpKind::Decimal,
            "string" => OpKind::Str,
            "bool" => OpKind::Bool,
            // Containers carry their element kinds so an index read resolves as an operand (T6d).
            "List" => OpKind::List(Box::new(targs.first().map_or(OpKind::Other, sub))),
            "Map" => OpKind::Map(
                Box::new(targs.first().map_or(OpKind::Other, sub)),
                Box::new(targs.get(1).map_or(OpKind::Other, sub)),
            ),
            // Non-arithmetic primitives — no native operand specialization. `null` (a `T | null` member)
            // is `Other`, which `coalesce_kind` reads as may-be-null — never a class named `null`.
            "void" | "never" | "empty" | "bytes" | "Set" | "null" => OpKind::Other,
            // A user-defined class/enum/interface name → `Class`, so field reads on a value of this
            // type resolve through `class_field_kinds` (T6b).
            other if targs.is_empty() => OpKind::Class(other.to_string()),
            // A generic INSTANTIATION (`Box<decimal>`, `Option<Money>`): keep the class AND its type
            // arguments, so `==` can see a decimal behind them (DEC-557). The `Class` head is first.
            other => {
                let mut parts = vec![OpKind::Class(other.to_string())];
                parts.extend(targs.iter().map(sub));
                OpKind::Wrapped(parts)
            }
        },
        // `T?`, `A | B`, `A & B` wrap their components (DEC-557): no operator specialization, but a
        // decimal inside one must stay visible to `==`.
        Type::Optional { inner, .. } => OpKind::Wrapped(vec![sub(inner)]),
        Type::Union(ms, _) | Type::Intersection(ms, _) => {
            OpKind::Wrapped(ms.iter().map(sub).collect())
        }
        // DEC-504 / Invariant 7: a tuple annotation carries each position's own kind. This is the
        // arm that makes an ANNOTATED (or materialized) tuple local resolve `t.bp + 1` as int
        // arithmetic instead of falling through to the erased list literal's first element.
        Type::Tuple(members, ..) => OpKind::Tuple(members.iter().map(sub).collect()),
        // GENERIC-OPERAND-CHECKED-ARITH: a declaring type's parameter takes its type argument.
        Type::Erased(_, Some(i)) => args.get(*i).cloned().unwrap_or(OpKind::Other),
        _ => OpKind::Other,
    }
}

/// Does `ty` name a declaring type's erased parameter anywhere (`T`, `List<T>`, `T?`)?
fn names_param(ty: &Type) -> bool {
    match ty {
        Type::Erased(_, index) => index.is_some(),
        Type::Named { args, .. } => args.iter().any(names_param),
        Type::Optional { inner, .. } => names_param(inner),
        Type::FixedList { elem, .. } => names_param(elem),
        Type::Union(ms, _) | Type::Intersection(ms, _) | Type::Tuple(ms, ..) => {
            ms.iter().any(names_param)
        }
        // A function type's kind is `Other` whatever its parameters; `var` never reaches here.
        Type::Function { .. } | Type::Infer(_) => false,
    }
}

/// The type arguments of `subj` when it is an instantiation of `owner` itself
/// (`Wrapped([Class(owner), args…])`); `None` for any other kind, an optional included.
fn type_args_of<'k>(subj: &'k OpKind, owner: &str) -> Option<&'k [OpKind]> {
    let OpKind::Wrapped(parts) = subj else {
        return None;
    };
    match parts.split_first() {
        Some((OpKind::Class(head), args)) if head == owner => Some(args),
        _ => None,
    }
}

impl Transpiler {
    /// The kind of a member of declared type `ty` on `owner`, read off `recv`: the type arguments
    /// substituted, when `ty` names `owner`'s parameters and `recv` instantiates `owner`. `None`
    /// otherwise, and the caller keeps its non-generic answer.
    pub(super) fn substituted(
        &self,
        ty: Option<&Type>,
        recv: &OpKind,
        owner: &str,
    ) -> Option<OpKind> {
        let ty = ty.filter(|t| names_param(t))?;
        Some(kind_of_type_in(ty, type_args_of(recv, owner)?))
    }

    /// The declared type of `class`'s OWN field, hook or promoted constructor parameter `field`.
    pub(super) fn own_field_type(&self, class: &str, field: &str) -> Option<Type> {
        self.class_field_types.get(class)?.get(field).cloned()
    }

    /// The declared return type of `class`'s OWN method `method`; `None` when overloads disagree.
    pub(super) fn own_method_ret_type(&self, class: &str, method: &str) -> Option<Type> {
        self.method_ret_types
            .get(&(class.to_string(), method.to_string()))?
            .clone()
    }

    /// The kind of payload `i` of variant `en.vname`, the scrutinee being of kind `subj`. One source
    /// for the arm's emission (`classify_pattern`) and the match value's join (`binder_kinds`), so the
    /// two can never type the same binder differently.
    pub(super) fn payload_kind(&self, en: &str, vname: &str, i: usize, subj: &OpKind) -> OpKind {
        let key = (en.to_string(), vname.to_string());
        let ty = self.variant_field_types.get(&key).and_then(|ts| ts.get(i));
        if let Some(k) = self.substituted(ty, subj, en) {
            return k;
        }
        self.variant_field_kinds
            .get(&key)
            .and_then(|ks| ks.get(i))
            .cloned()
            .unwrap_or(OpKind::Other)
    }

    /// The kind of field `field` matched by a struct pattern `class { … }` against a scrutinee of kind
    /// `subj`; shared by `classify_pattern` and `binder_kinds` like [`Self::payload_kind`].
    pub(super) fn struct_field_kind(&self, class: &str, field: &str, subj: &OpKind) -> OpKind {
        let own = self.own_field_type(class, field);
        self.substituted(own.as_ref(), subj, class)
            .unwrap_or_else(|| self.lookup_field_kind(class, field))
    }
}
