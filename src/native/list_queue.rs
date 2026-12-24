//! `Core.Native.List`: the two steps of `Core.PriorityQueue` no public `Core.List` function does in one
//! pass (PERF-DEQUE-PRIORITYQUEUE). Reserved for the prelude, like every `Core.Native` module.

use super::list_update::update;
use super::{NativeEval, NativeFn};
use crate::types::Ty;
use crate::value::faults::FAULT_INDEX_OOB;
use crate::value::Value;

/// `indexOfMax(List<int>) -> int`: where the first of the greatest elements is, -1 for an empty list.
fn index_of_max(args: &[Value], _out: &mut String) -> Result<Value, String> {
    let wrong = || "Core.Native.List.indexOfMax expects (List<int>)".to_string();
    let [Value::List(xs)] = args else {
        return Err(wrong());
    };
    let mut best = (-1, i64::MIN);
    for (i, x) in xs.iter().enumerate() {
        let Value::Int(n) = x else {
            return Err(wrong());
        };
        if *n > best.1 || best.0 < 0 {
            best = (i as i64, *n);
        }
    }
    Ok(Value::Int(best.0))
}

/// `removeAt(List<T>, int) -> List<T>`: the list without its element `at`, which the caller knows to be
/// in range; the elements after it move up.
fn remove_at(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [list @ Value::List(_), Value::Int(at)] => {
            let at = usize::try_from(*at).map_err(|_| FAULT_INDEX_OOB)?;
            if !matches!(&*list, Value::List(xs) if at < xs.len()) {
                return Err(FAULT_INDEX_OOB.into());
            }
            update(list, 0, |items| {
                items.remove(at);
            })
        }
        _ => Err("Core.Native.List.removeAt expects (List<T>, int)".into()),
    }
}

pub(crate) fn list_queue_natives() -> Vec<NativeFn> {
    let list = || Ty::List(Box::new(Ty::Param("T".into())));
    vec![
        NativeFn {
            module: "Core.Native.List",
            name: "indexOfMax",
            params: vec![Ty::List(Box::new(Ty::Int))],
            ret: Ty::Int,
            pure: true,
            eval: NativeEval::Pure(index_of_max),
            lift_from: &[],
            // The prelude passes a field, so reading the argument three times has no effect.
            php: |a| {
                format!(
                    "({0} === [] ? -1 : array_search(max({0}), {0}, true))",
                    a[0]
                )
            },
        },
        NativeFn {
            module: "Core.Native.List",
            name: "removeAt",
            params: vec![list(), Ty::Int],
            ret: list(),
            pure: true,
            eval: NativeEval::Update(remove_at),
            lift_from: &[],
            php: |a| {
                format!(
                    "array_merge(array_slice({0}, 0, {1}), array_slice({0}, {1} + 1))",
                    a[0], a[1]
                )
            },
        },
    ]
}
