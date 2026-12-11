//! Runtime overload dispatch (M-RT method/function overloading).
//!
//! Phorj overloading is **dynamic multiple dispatch**: the runtime types of the arguments select
//! the most-specific matching overload. The selection runs identically in the tree-walking
//! interpreter and the stack VM — both feed the *same* [`ParamKind`]s (derived from the static
//! parameter types via [`param_kind`]) to the *same* [`select_overload`], so a call resolves to the
//! same body on both backends: byte-identical by construction. The PHP transpiler emits the
//! equivalent `is_*`/`instanceof` dispatcher, so real PHP agrees too.
//!
//! An optional or union parameter dispatches on its members, `null` included ([`ParamKind::OneOf`],
//! UNION-OVERLOAD-NULL-DISPATCH). A type that cannot be told apart at run time (an intersection,
//! an erased generic, a tuple, a fixed-length list, or an optional or union with such a member or
//! an `Html`/`Attr` one) collapses to [`ParamKind::Any`].

use crate::ast::Type;
use crate::value::Value;
use std::collections::BTreeMap;

/// A runtime-checkable summary of a parameter's static type — enough to test an argument *value* at
/// a call site without any static-type information at runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamKind {
    Int,
    Float,
    Decimal,
    Bool,
    Str,
    Bytes,
    List,
    Map,
    Set,
    Fn,
    /// A class, interface, or enum type by name. Matches an instance of that class (or a subtype via
    /// the `class_implements` oracle), or an enum value of that exact type.
    Named(String),
    /// `null`, as a member of an optional or a union.
    Null,
    /// An optional or union parameter: a value matches when it matches one of the members (each
    /// an atom, never `Any` or another `OneOf`; deduplicated, in source order).
    OneOf(Vec<ParamKind>),
    /// Any value — the fallback for types not distinguished at runtime (intersection, erased
    /// generic, tuple, fixed-length list). Matches everything; least specific.
    Any,
}

/// One overload set as the VM stores it: each candidate's parameter kinds paired with the compiled
/// function index to call when that candidate is selected. [`select_overload`] returns the position
/// in this list; the caller calls `set[pos].1`.
pub type OverloadSet = Vec<(Vec<ParamKind>, usize)>;

/// Derive the runtime [`ParamKind`] of a parameter from its static type.
pub fn param_kind(ty: &Type) -> ParamKind {
    match ty {
        Type::Named { name, .. } => match name.as_str() {
            "int" => ParamKind::Int,
            "float" => ParamKind::Float,
            "decimal" => ParamKind::Decimal,
            "bool" => ParamKind::Bool,
            // DEC-253: `int | null` keeps `null` as a union member named `null` (the checker folds
            // it into an optional only in its own types), so it is the null kind, not a class.
            "null" => ParamKind::Null,
            // `Html` and `Attr` stay `Named`: at run time they are strings, so a string kind would
            // let a raw string reach an `Html` parameter beside a `string?` or union overload.
            // Such an overload is never selected (HTML-OVERLOAD-NEVER-SELECTED).
            "string" => ParamKind::Str,
            "bytes" => ParamKind::Bytes,
            "List" => ParamKind::List,
            "Map" => ParamKind::Map,
            "Set" => ParamKind::Set,
            other => ParamKind::Named(other.to_string()),
        },
        Type::Function { .. } => ParamKind::Fn,
        Type::Optional { inner, .. } => one_of(&[inner.as_ref()], true),
        Type::Union(members, _) => one_of(&members.iter().collect::<Vec<_>>(), false),
        _ => ParamKind::Any,
    }
}

/// The kind of an optional or union: its members' kinds (and `null` for an optional) flattened
/// into one [`ParamKind::OneOf`], or `Any` when a member cannot be told apart at run time (`Any`
/// itself, or `Html`/`Attr`, which are strings at run time and would match nothing).
fn one_of(members: &[&Type], nullable: bool) -> ParamKind {
    let mut alts = Vec::new();
    if nullable {
        alts.push(ParamKind::Null);
    }
    for m in members {
        match param_kind(m) {
            ParamKind::Any => return ParamKind::Any,
            ParamKind::Named(n) if n == "Html" || n == "Attr" => return ParamKind::Any,
            ParamKind::OneOf(inner) => alts.extend(inner),
            k => alts.push(k),
        }
    }
    let mut uniq: Vec<ParamKind> = Vec::with_capacity(alts.len());
    for k in alts {
        if !uniq.contains(&k) {
            uniq.push(k); // source order, so the emitted PHP test reads as written
        }
    }
    ParamKind::OneOf(uniq)
}

/// The alternatives of a kind: a `OneOf`'s members, else the kind itself.
fn alts(k: &ParamKind) -> &[ParamKind] {
    match k {
        ParamKind::OneOf(v) => v,
        other => std::slice::from_ref(other),
    }
}

/// Concrete class `a` is a subtype of `b`: equal, or `a` implements/extends interface `b`
/// (transitively) — read from the flattened `class_implements` map both backends already hold.
fn is_subtype(a: &str, b: &str, oracle: &BTreeMap<String, Vec<String>>) -> bool {
    a == b || oracle.get(a).is_some_and(|v| v.iter().any(|i| i == b))
}

/// Whether argument value `v` matches parameter kind `k`.
fn kind_matches(k: &ParamKind, v: &Value, oracle: &BTreeMap<String, Vec<String>>) -> bool {
    match (k, v) {
        (ParamKind::Any, _) => true,
        (ParamKind::OneOf(ks), _) => ks.iter().any(|k| kind_matches(k, v, oracle)),
        (ParamKind::Null, Value::Null) => true,
        (ParamKind::Int, Value::Int(_)) => true,
        (ParamKind::Float, Value::Float(_)) => true,
        (ParamKind::Decimal, Value::Decimal { .. }) => true,
        (ParamKind::Bool, Value::Bool(_)) => true,
        (ParamKind::Str, Value::Str(_)) => true,
        (ParamKind::Bytes, Value::Bytes(_)) => true,
        (ParamKind::List, Value::List(_)) => true,
        (ParamKind::Map, Value::Map(_)) => true,
        (ParamKind::Set, Value::Set(_)) => true,
        (ParamKind::Fn, Value::Closure(_)) => true,
        (ParamKind::Named(n), Value::Instance(inst)) => is_subtype(&inst.class, n, oracle),
        (ParamKind::Named(n), Value::Enum(e)) => e.ty.as_ref() == n.as_str(),
        // The two built-in handle types (`Task<T>`, `Channel<T>`): no user type may take their names.
        (ParamKind::Named(n), Value::Task(_)) => n.as_str() == "Task",
        (ParamKind::Named(n), Value::Channel(..)) => n.as_str() == "Channel",
        // A lazy Json node's type is always the `Json` enum (DEC-294) — match without materializing.
        #[cfg(feature = "json")]
        (ParamKind::Named(n), Value::JsonLazy(_)) => n.as_str() == "Json",
        _ => false,
    }
}

/// Whether `a` is at least as specific as `b` at one parameter position: `b` is the catch-all
/// `Any`, or every alternative of `a` is equal to, or (for `Named`) a class subtype of, some
/// alternative of `b` (`int` is at least as specific as `int?`, `int?` as `int | string | null`).
fn at_least_as_specific(
    a: &ParamKind,
    b: &ParamKind,
    oracle: &BTreeMap<String, Vec<String>>,
) -> bool {
    match (a, b) {
        (_, ParamKind::Any) => true,
        (ParamKind::Any, _) => false,
        _ => alts(a).iter().all(|x| {
            alts(b).iter().any(|y| match (x, y) {
                (ParamKind::Named(x), ParamKind::Named(y)) => is_subtype(x, y, oracle),
                _ => x == y,
            })
        }),
    }
}

/// Whether overload `a` is strictly more specific than `b` (at least as specific in every position,
/// and strictly more in at least one). Used by the transpiler to order an overload set's dispatch
/// branches most-specific-first, so the emitted PHP `if`-chain picks the same body the backends'
/// `select_overload` does for a resolvable call.
pub fn dominates(a: &[ParamKind], b: &[ParamKind], oracle: &BTreeMap<String, Vec<String>>) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| at_least_as_specific(x, y, oracle))
        && a.iter()
            .zip(b)
            .any(|(x, y)| !at_least_as_specific(y, x, oracle))
}

/// The PHP test family of a kind: kinds in one family share a PHP test (`is_string`, `is_array`),
/// `None` for the kinds whose test can overlap another's (`Any` matches everything, and two class
/// names can share an instance).
fn php_family(k: &ParamKind) -> Option<u8> {
    match k {
        ParamKind::Int => Some(0),
        ParamKind::Float => Some(1),
        ParamKind::Bool => Some(2),
        ParamKind::Str | ParamKind::Bytes | ParamKind::Decimal => Some(3),
        ParamKind::List | ParamKind::Map | ParamKind::Set => Some(4),
        ParamKind::Fn => Some(5),
        ParamKind::Null => Some(6),
        ParamKind::Named(_) | ParamKind::OneOf(_) | ParamKind::Any => None,
    }
}

/// Whether the transpiled PHP tests of two overloads can never both hold for one argument tuple:
/// the arities differ, or at some position the tests belong to different families (a class test
/// against a scalar, array or closure test included). Lets the PHP dispatcher skip a redundant
/// exclusion; `false` only costs a test.
pub fn php_tests_disjoint(a: &[ParamKind], b: &[ParamKind]) -> bool {
    a.len() != b.len()
        || a.iter()
            .zip(b)
            .any(|(x, y)| match (php_family(x), php_family(y)) {
                (Some(f), Some(g)) => f != g,
                (Some(_), None) => matches!(y, ParamKind::Named(_)),
                (None, Some(_)) => matches!(x, ParamKind::Named(_)),
                (None, None) => false,
            })
}

/// Why an overloaded call could not resolve to a single body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectErr {
    /// No overload's parameter kinds match the arguments (the checker rejects this for a well-typed
    /// call; the backends fault defensively + identically).
    NoMatch,
    /// Two or more overloads match and none is strictly most-specific (cross-cutting multi-argument
    /// ambiguity). A clean, byte-identical runtime fault.
    Ambiguous,
}

/// Select the unique most-specific overload whose parameter kinds all match `args`, returning its
/// index into `candidates`. Most-specific = a matching candidate at least as specific as every other
/// matching candidate in every position; if exactly one such dominator exists it wins, else the call
/// is [`SelectErr::Ambiguous`]. Identical-signature candidates cannot occur (`E-OVERLOAD-DUPLICATE`).
pub fn select_overload(
    candidates: &[Vec<ParamKind>],
    args: &[Value],
    oracle: &BTreeMap<String, Vec<String>>,
) -> Result<usize, SelectErr> {
    let matching: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, ks)| {
            ks.len() == args.len() && ks.iter().zip(args).all(|(k, v)| kind_matches(k, v, oracle))
        })
        .map(|(i, _)| i)
        .collect();
    match matching.len() {
        0 => return Err(SelectErr::NoMatch),
        1 => return Ok(matching[0]),
        _ => {}
    }
    let dominators: Vec<usize> = matching
        .iter()
        .copied()
        .filter(|&i| {
            matching.iter().all(|&j| {
                candidates[i]
                    .iter()
                    .zip(&candidates[j])
                    .all(|(a, b)| at_least_as_specific(a, b, oracle))
            })
        })
        .collect();
    if dominators.len() == 1 {
        Ok(dominators[0])
    } else {
        Err(SelectErr::Ambiguous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_and_attr_dispatch_as_their_own_names_not_as_strings() {
        // An `Html` value is a string at run time: a string kind would let a raw string reach an
        // `Html` overload (HTML-OVERLOAD-NEVER-SELECTED keeps them unselected until they get a tag).
        for name in ["Html", "Attr"] {
            let ty = Type::Named {
                name: name.to_string(),
                args: Vec::new(),
                span: crate::token::Span {
                    start: 0,
                    len: 0,
                    line: 1,
                    col: 1,
                },
            };
            assert!(
                matches!(param_kind(&ty), ParamKind::Named(n) if n == name),
                "{name}"
            );
        }
    }
}
