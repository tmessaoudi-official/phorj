//! Collection pass — the `E-OVERLOAD-ERASE` rule: which overload sets the transpiled PHP
//! dispatcher would resolve differently from the engines' runtime dispatch.

use crate::types::Ty;

/// PHP-erasure key of a type: types PHP cannot distinguish at runtime share a key. `string`/`bytes`
/// both erase to PHP `string`; `List`/`Map`/`Set` all to PHP `array`; an `Optional<T>` keys by its
/// inner type. Everything else keys by its own `Display` (distinct), so only genuinely PHP-ambiguous
/// pairs collide. Used by `validate_new_overload` to reject overloads the transpiler can't dispatch.
pub(in crate::checker) fn php_erasure_key(t: &Ty) -> String {
    match t {
        Ty::String | Ty::Bytes | Ty::Decimal | Ty::Html | Ty::Attr => "php:string".to_string(),
        Ty::List(_) | Ty::Map(..) | Ty::Set(_) => "php:array".to_string(),
        Ty::Optional(inner) => format!("php:?{}", php_erasure_key(inner)),
        other => format!("ty:{other}"),
    }
}

/// The concrete types a parameter of type `t` can hold: an optional's inner type and `null`, every
/// member of a union, else `t` itself.
fn held_types(t: &Ty, out: &mut Vec<Ty>) {
    match t {
        Ty::Optional(inner) => {
            held_types(inner, out);
            out.push(Ty::Null);
        }
        Ty::Union(members) => members.iter().for_each(|m| held_types(m, out)),
        other => out.push(other.clone()),
    }
}

fn php_string(t: &Ty) -> bool {
    matches!(
        t,
        Ty::String | Ty::Bytes | Ty::Decimal | Ty::Html | Ty::Attr
    )
}

fn php_array(t: &Ty) -> bool {
    matches!(
        t,
        Ty::List(_) | Ty::Map(..) | Ty::Set(_) | Ty::FixedList(..) | Ty::Tuple(..)
    )
}

fn php_object(t: &Ty) -> bool {
    matches!(t, Ty::Named(..) | Ty::Intersection(_))
}

/// Whether the transpiled dispatcher's test for a parameter of type `a` (`is_int`, `is_string`,
/// `is_array`, `instanceof`, or `true` for a parameter that dispatches as any value) can pass a
/// value of the concrete type `h`. A type parameter `h` can hold any type. Two class-like types
/// count as overlapping: the class hierarchy is not known yet at collection, and a subclass or
/// an implementer can pass both `instanceof` tests.
fn php_test_accepts(a: &Ty, h: &Ty) -> bool {
    if matches!(h, Ty::Param(_)) {
        return true;
    }
    match a {
        Ty::Int | Ty::Float | Ty::Bool => a == h,
        t if php_string(t) => php_string(h),
        Ty::List(_) | Ty::Map(..) | Ty::Set(_) => php_array(h),
        Ty::Function(..) => matches!(h, Ty::Function(..)),
        Ty::Named(..) => php_object(h),
        _ => true,
    }
}

/// Whether the transpiled test for `a` can pass a value of `h` that the engines' runtime kind for
/// `a` refuses: a `decimal` parameter's `is_string` passes a `string`, a `List` parameter's
/// `is_array` passes a `Map`, and a type parameter can hold the other string or array type.
/// `Html` and `Attr` match no value at run time (HTML-OVERLOAD-NEVER-SELECTED).
fn php_test_wider(a: &Ty, h: &Ty) -> bool {
    if matches!(h, Ty::Param(_)) {
        return php_string(a) || matches!(a, Ty::List(_) | Ty::Map(..) | Ty::Set(_));
    }
    let native = match a {
        Ty::Html | Ty::Attr => false,
        Ty::List(_) => matches!(h, Ty::List(_) | Ty::FixedList(..)),
        Ty::Map(..) => matches!(h, Ty::Map(..)),
        Ty::Set(_) => matches!(h, Ty::Set(_)),
        Ty::Int | Ty::Float | Ty::Bool | Ty::String | Ty::Bytes | Ty::Decimal => a == h,
        Ty::Function(..) => matches!(h, Ty::Function(..)),
        Ty::Named(..) => php_object(h),
        _ => true,
    };
    php_test_accepts(a, h) && !native
}

/// Whether, in the transpiled dispatcher, overload `a`'s test can take a call the engines give to
/// overload `b`: at every position `a`'s PHP test passes some value `b` can hold, and at some
/// position it passes one the engines' runtime kind for `a` refuses (or, the original rule, two
/// different types PHP holds alike face each other).
fn php_test_steals(a: &[Ty], b: &[Ty]) -> bool {
    let mut cross = false;
    for (x, y) in a.iter().zip(b) {
        let mut held = Vec::new();
        held_types(y, &mut held);
        if !held.iter().any(|h| php_test_accepts(x, h)) {
            return false;
        }
        cross |= held.iter().any(|h| php_test_wider(x, h));
        cross |= x != y && php_erasure_key(x) == php_erasure_key(y);
    }
    cross
}

/// Two overload parameter lists are *PHP-erasure-alike* when they have the same arity, are not
/// literally identical (that case is `E-OVERLOAD-DUPLICATE`), and the transpiled dispatcher's test
/// for one can take a call the engines give to the other: `f(string)` vs `f(bytes)`, `f(decimal)`
/// vs `f(string?)` (an optional or union parameter dispatches as "any value", and its PHP test is
/// `true`; OPTIONAL-OVERLOAD-PHP-ORDER), `f(decimal, int?)` vs `f(string?, string)`, `f(decimal,
/// Animal)` vs `f(string?, Dog)`, and a generic class's `m(T)` vs `m(decimal)` (a type parameter
/// can hold any type). Such a pair is `E-OVERLOAD-ERASE`.
pub(in crate::checker) fn overloads_erase_alike(a: &[Ty], b: &[Ty]) -> bool {
    if a.len() != b.len() || a == b {
        return false;
    }
    php_test_steals(a, b) || php_test_steals(b, a)
}
