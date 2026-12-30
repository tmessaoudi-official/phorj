use super::set_update::{set_add, set_remove, set_union};
use super::*;
use crate::types::Ty;
use crate::value::{alloc, HKey, NoRoom, Value, ValueSet};

fn set_of(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(xs)] => {
            let s = crate::value::build_set(alloc::collect(xs.len(), 0, xs.iter().cloned())?)?;
            Ok(Value::Set(std::rc::Rc::new(s)))
        }
        _ => Err("Set.of expects (List<T>)".into()),
    }
}
fn set_contains(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(s), elem] => {
            let hk = crate::value::HKey::from_value(elem)
                .ok_or_else(|| format!("invalid set element: {}", elem.type_name()))?;
            Ok(Value::Bool(s.contains(&hk)?))
        }
        _ => Err("Set.contains expects (Set<T>, T)".into()),
    }
}
fn set_size(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(s)] => Ok(Value::Int(s.len() as i64)),
        _ => Err("Set.size expects (Set<T>)".into()),
    }
}
/// The elements of `a` that `wanted` takes, in `a`'s order.
fn kept(a: &ValueSet, wanted: impl Fn(&HKey) -> Result<bool, NoRoom>) -> Result<Value, String> {
    let mut out = ValueSet::default();
    for k in a.iter() {
        if wanted(k)? {
            out.insert(k.clone())?;
        }
    }
    Ok(Value::Set(std::rc::Rc::new(out)))
}
/// Whether `all` holds every element of `part`.
fn holds(all: &ValueSet, part: &ValueSet) -> Result<Value, String> {
    for k in part.iter() {
        if !all.contains(k)? {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}
/// `intersection(a, b) -> Set<T>` — elements of `a` that are also in `b`, in `a`'s order.
fn set_intersection(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(a), Value::Set(b)] => kept(a, |k| b.contains(k)),
        _ => Err("Set.intersection expects (Set<T>, Set<T>)".into()),
    }
}
/// `difference(a, b) -> Set<T>` — elements of `a` not in `b`, in `a`'s order.
fn set_difference(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(a), Value::Set(b)] => kept(a, |k| Ok(!b.contains(k)?)),
        _ => Err("Set.difference expects (Set<T>, Set<T>)".into()),
    }
}

/// `isSubset(a, b) -> bool` — every element of `a` is in `b`.
fn set_is_subset(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(a), Value::Set(b)] => holds(b, a),
        _ => Err("Set.isSubset expects (Set<T>, Set<T>)".into()),
    }
}
/// `Set.isSuperset(a, b) -> bool` — a ⊇ b, the symmetric partner of `isSubset` (`a.isSuperset(b)` ≡
/// `b.isSubset(a)`): every element of `b` is in `a`.
fn set_is_superset(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(a), Value::Set(b)] => holds(a, b),
        _ => Err("Set.isSuperset expects (Set<T>, Set<T>)".into()),
    }
}

fn set_is_empty(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(s)] => Ok(Value::Bool(s.is_empty())),
        _ => Err("Set.isEmpty expects (Set<T>)".into()),
    }
}

/// `Set.toList(Set<T>) -> List<T>` — the elements as a list in insertion order (the set's stored order).
fn set_to_list(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Set(s)] => Ok(Value::List(std::rc::Rc::new(alloc::collect(
            s.len(),
            0,
            s.iter().map(HKey::to_value),
        )?))),
        _ => Err("Set.toList expects (Set<T>)".into()),
    }
}

/// A set in the generated PHP is an object (`src/transpile/set_php.rs`): `$s->contains($x)`.
fn on(args: &[String], method: &str) -> String {
    let set = parg(args, 0);
    let bare = set.starts_with('$')
        && set[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let set = if bare {
        set.to_string()
    } else {
        format!("({set})")
    };
    format!(
        "{set}->{method}({})",
        args.get(1..).unwrap_or_default().join(", ")
    )
}

/// The `Core.Set` registry entries (M-RT S7b). All generic over the element type `T`.
pub(crate) fn set_natives() -> Vec<NativeFn> {
    let t = || Ty::Param("T".into());
    vec![
        NativeFn {
            module: "Core.Set",
            name: "isEmpty",
            params: vec![Ty::Set(Box::new(t()))],
            ret: Ty::Bool,
            pure: true,
            eval: NativeEval::Pure(set_is_empty),
            lift_from: &[],
            php: |a| format!("count({}) === 0", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Set",
            name: "toList",
            params: vec![Ty::Set(Box::new(t()))],
            ret: Ty::List(Box::new(t())),
            pure: true,
            eval: NativeEval::Pure(set_to_list),
            lift_from: &[],
            php: |a| on(a, "toList"),
        },
        NativeFn {
            module: "Core.Set",
            name: "of",
            params: vec![Ty::List(Box::new(t()))],
            ret: Ty::Set(Box::new(t())),
            pure: true,
            eval: NativeEval::Pure(set_of),
            lift_from: &[],
            php: |a| format!("\\__PhorjSet::of({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Set",
            name: "contains",
            params: vec![Ty::Set(Box::new(t())), t()],
            ret: Ty::Bool,
            pure: true,
            eval: NativeEval::Pure(set_contains),
            lift_from: &[],
            php: |a| on(a, "contains"),
        },
        NativeFn {
            module: "Core.Set",
            name: "size",
            params: vec![Ty::Set(Box::new(t()))],
            ret: Ty::Int,
            pure: true,
            eval: NativeEval::Pure(set_size),
            lift_from: &[],
            php: |a| format!("count({})", parg(a, 0)),
        },
        // Set algebra — each returns a new set; the result order follows the FIRST set (and, for
        // union, the second set's new elements after it).
        NativeFn {
            module: "Core.Set",
            name: "union",
            params: vec![Ty::Set(Box::new(t())), Ty::Set(Box::new(t()))],
            ret: Ty::Set(Box::new(t())),
            pure: true,
            eval: NativeEval::Update(set_union),
            lift_from: &[],
            php: |a| on(a, "union"),
        },
        NativeFn {
            module: "Core.Set",
            name: "intersection",
            params: vec![Ty::Set(Box::new(t())), Ty::Set(Box::new(t()))],
            ret: Ty::Set(Box::new(t())),
            pure: true,
            eval: NativeEval::Pure(set_intersection),
            lift_from: &[],
            php: |a| on(a, "intersection"),
        },
        NativeFn {
            module: "Core.Set",
            name: "difference",
            params: vec![Ty::Set(Box::new(t())), Ty::Set(Box::new(t()))],
            ret: Ty::Set(Box::new(t())),
            pure: true,
            eval: NativeEval::Pure(set_difference),
            lift_from: &[],
            php: |a| on(a, "difference"),
        },
        // `add` / `remove` return a new set (sets are immutable); `isSubset` is a containment test.
        NativeFn {
            module: "Core.Set",
            name: "add",
            params: vec![Ty::Set(Box::new(t())), t()],
            ret: Ty::Set(Box::new(t())),
            pure: true,
            eval: NativeEval::Update(set_add),
            lift_from: &[],
            php: |a| on(a, "add"),
        },
        NativeFn {
            module: "Core.Set",
            name: "remove",
            params: vec![Ty::Set(Box::new(t())), t()],
            ret: Ty::Set(Box::new(t())),
            pure: true,
            eval: NativeEval::Update(set_remove),
            lift_from: &[],
            php: |a| on(a, "remove"),
        },
        NativeFn {
            module: "Core.Set",
            name: "isSubset",
            params: vec![Ty::Set(Box::new(t())), Ty::Set(Box::new(t()))],
            ret: Ty::Bool,
            pure: true,
            eval: NativeEval::Pure(set_is_subset),
            lift_from: &[],
            php: |a| on(a, "isSubset"),
        },
        NativeFn {
            module: "Core.Set",
            name: "isSuperset",
            params: vec![Ty::Set(Box::new(t())), Ty::Set(Box::new(t()))],
            ret: Ty::Bool,
            pure: true,
            eval: NativeEval::Pure(set_is_superset),
            lift_from: &[],
            php: |a| on(a, "isSuperset"),
        },
    ]
}

#[cfg(test)]
#[path = "set_tests.rs"]
mod tests;
