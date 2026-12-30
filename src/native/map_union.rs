//! `Core.Map.union` (DEC-534, scout row 5q): PHP's array union `$a + $b` as a named native, so `+`
//! stays arithmetic-only. Updates its left map like the natives in `map_update.rs`.
use super::map_update::update;
use super::*;
use crate::types::Ty;
use crate::value::Value;

/// `union(a, b) -> Map<K,V>`: `a`'s entries in order, then `b`'s entries whose
/// key `a` lacks. PHP's array union `$a + $b` as a named native, so `+` stays arithmetic-only: on a
/// shared key the LEFT value wins, the mirror of `Map.merge`.
fn map_union(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [a @ Value::Map(_), Value::Map(b)] => update(a, |entries| {
            for (k, v) in b.iter() {
                if !entries.contains_key(k)? {
                    entries.insert(k.clone(), v.clone())?;
                }
            }
            Ok(())
        }),
        _ => Err("Map.union expects (Map<K, V>, Map<K, V>)".into()),
    }
}

pub(crate) fn map_union_natives() -> Vec<NativeFn> {
    let map = || {
        Ty::Map(
            Box::new(Ty::Param("K".into())),
            Box::new(Ty::Param("V".into())),
        )
    };
    vec![NativeFn {
        module: "Core.Map",
        name: "union",
        params: vec![map(), map()],
        ret: map(),
        pure: true,
        eval: NativeEval::Update(map_union),
        // PHP `+` is an operator, not a function, so there is no `lift_from` name: the lifter maps
        // the operator itself, and only where it knows both operands are maps (DEC-534).
        lift_from: &[],
        // Ladder case 1: PHP's own `+` IS this operation (left wins, left order, then right's new keys,
        // int keys kept). Parenthesised so it composes inside any enclosing expression.
        php: |a| format!("({} + {})", parg(a, 0), parg(a, 1)),
    }]
}
