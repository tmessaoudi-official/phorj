//! Collection pass — the `E-OVERLOAD-ERASE` rule: which overload sets the transpiled PHP
//! dispatcher would resolve differently from the engines' runtime dispatch.

use crate::types::Ty;

/// PHP-erasure key of a type: types PHP cannot distinguish at runtime share a key. `string`/`bytes`
/// both erase to PHP `string`; `List` and `Map` to PHP `array` (a `Set` is a class there, DEC-851); an `Optional<T>` keys by its
/// inner type. Everything else keys by its own `Display` (distinct), so only genuinely PHP-ambiguous
/// pairs collide. Used by `validate_new_overload` to reject overloads the transpiler can't dispatch.
pub(in crate::checker) fn php_erasure_key(t: &Ty) -> String {
    match t {
        Ty::String | Ty::Bytes | Ty::Decimal | Ty::Html | Ty::Attr => "php:string".to_string(),
        Ty::List(_) | Ty::Map(..) => "php:array".to_string(),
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
        Ty::List(_) | Ty::Map(..) | Ty::FixedList(..) | Ty::Tuple(..)
    )
}

fn php_object(t: &Ty) -> bool {
    matches!(t, Ty::Named(..) | Ty::Intersection(_))
}

/// The members an optional or union parameter dispatches on (its inner type's members and `null`
/// for an optional), or `None` when it dispatches as any value: a member is a type parameter, an
/// intersection, a tuple, a fixed-length list, or `Html`/`Attr` (treated as opaque here on purpose:
/// see [`native_accepts`]).
/// `Some` only for an optional or a union.
fn dispatch_members(t: &Ty) -> Option<Vec<Ty>> {
    if !matches!(t, Ty::Optional(_) | Ty::Union(_)) {
        return None;
    }
    let mut held = Vec::new();
    held_types(t, &mut held);
    let opaque = |m: &Ty| {
        matches!(
            m,
            Ty::Param(_)
                | Ty::Intersection(_)
                | Ty::Tuple(..)
                | Ty::FixedList(..)
                | Ty::Html
                | Ty::Attr
        )
    };
    (!held.iter().any(opaque)).then_some(held)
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
    if let Some(ms) = dispatch_members(a) {
        return ms.iter().any(|m| php_test_accepts(m, h));
    }
    match a {
        Ty::Null => matches!(h, Ty::Null),
        Ty::Int | Ty::Float | Ty::Bool => a == h,
        t if php_string(t) => php_string(h),
        Ty::List(_) | Ty::Map(..) => php_array(h),
        Ty::Set(_) => matches!(h, Ty::Set(_)),
        Ty::Function(..) => matches!(h, Ty::Function(..)),
        Ty::Named(..) => php_object(h),
        _ => true,
    }
}

/// Whether the transpiled test for `a` can pass a value of `h` that the engines' runtime kind for
/// `a` refuses: a `decimal` parameter's `is_string` passes a `string`, a `List` parameter's
/// `is_array` passes a `Map`, and a type parameter can hold the other string or array type.
/// `Html` and `Attr` count as matching no value (see [`native_accepts`]).
fn php_test_wider(a: &Ty, h: &Ty) -> bool {
    let members = dispatch_members(a);
    if matches!(h, Ty::Param(_)) {
        let tested = |m: &Ty| php_string(m) || matches!(m, Ty::List(_) | Ty::Map(..));
        return members.map_or(tested(a), |ms| ms.iter().any(tested));
    }
    if let Some(ms) = members {
        return php_test_accepts(a, h) && !ms.iter().any(|m| native_accepts(m, h));
    }
    php_test_accepts(a, h) && !native_accepts(a, h)
}

/// Whether the engines' runtime kind for a parameter of the single (non-optional, non-union)
/// type `a` matches a value of the concrete type `h`.
fn native_accepts(a: &Ty, h: &Ty) -> bool {
    match a {
        Ty::Null => matches!(h, Ty::Null),
        // Deliberately `false`, though the engines dispatch `Html`/`Attr` as strings since
        // HTML-OVERLOAD-NEVER-SELECTED: counting them as refusing every string keeps each set where
        // a sibling could hold a raw string (`string?`, `string | int`, `decimal`, a type parameter)
        // `E-OVERLOAD-ERASE`, and that refusal is what keeps a raw string from ever reaching an
        // `Html` overload. Pinned by `a_raw_string_never_reaches_an_html_or_attr_overload`.
        Ty::Html | Ty::Attr => false,
        Ty::List(_) => matches!(h, Ty::List(_) | Ty::FixedList(..)),
        Ty::Map(..) => matches!(h, Ty::Map(..)),
        Ty::Set(_) => matches!(h, Ty::Set(_)),
        Ty::Int | Ty::Float | Ty::Bool | Ty::String | Ty::Bytes | Ty::Decimal => a == h,
        Ty::Function(..) => matches!(h, Ty::Function(..)),
        Ty::Named(..) => php_object(h),
        _ => true,
    }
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
/// vs `f(string?)` (OPTIONAL-OVERLOAD-PHP-ORDER), `f(decimal?)` vs `f(string | int)` (an optional
/// or union dispatches on its members, and a member's PHP test can be wider than its kind),
/// `f(decimal, Animal)` vs `f(string?, Dog)`, and a generic class's `m(T)` vs `m(decimal)` (a type
/// parameter can hold any type). Such a pair is `E-OVERLOAD-ERASE`.
pub(in crate::checker) fn overloads_erase_alike(a: &[Ty], b: &[Ty]) -> bool {
    if a.len() != b.len() || a == b {
        return false;
    }
    php_test_steals(a, b) || php_test_steals(b, a)
}
