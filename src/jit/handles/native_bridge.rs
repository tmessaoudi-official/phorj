//! The call from compiled code into a registered two-argument native (split out of `handles/mod.rs`,
//! Invariant 13).

use super::*;

/// The GENERIC pure 2-arg native BRIDGE — converts handle/raw args to `Value`s, calls the
/// REGISTERED native itself (`NativeEval::Pure` — the exact single-sourced VM kernel, so join /
/// contains / splitOnce / drop semantics can never drift), and converts the result back.
/// `meta` bit layout: [0..3) arg-a repr, [3..6) arg-b repr, [6..9) result repr
/// (0 = raw int/bool word, 2 = str handle, 3 = STR-list handle, 4 = INT-list handle),
/// [9] free a if owned, [10] free b if owned. Two-i64 return: `code` 0 = ok, 5 = redo on VM
/// (a native Err — the VM rerun renders the canonical fault — or a defensive mismatch).
pub(in crate::jit) extern "C" fn rt_u_native2(
    ctx: *mut UbCtx,
    id: i64,
    a: i64,
    b: i64,
    meta: i64,
) -> UbMapGetRet {
    let ctx = unsafe { &mut *ctx };
    let miss = UbMapGetRet { value: 0, code: 5 };
    let to_value = |ctx: &UbCtx, raw: i64, repr: i64| -> Option<Value> {
        match repr {
            0 => Some(Value::Int(raw)),
            2 => match ctx.str_bytes(raw) {
                Some(bytes) => match std::str::from_utf8(bytes) {
                    Ok(s) => Some(Value::Str(crate::phstr::PhStr::new(s))),
                    Err(_) => None,
                },
                None => match ctx.handles.get(raw as usize) {
                    Some(v @ Value::Str(_)) => Some(v.clone()),
                    _ => None,
                },
            },
            3 | 4 if ub_is_untagged(raw) => match ctx.handles.get(raw as usize) {
                // Boxed arg: O(1) Rc bump — the pure native reads the SAME Value the VM
                // would pass (byte-identical by construction, cheaper than materializing).
                Some(v @ Value::List(_)) => Some(v.clone()),
                _ => None,
            },
            3 => Some(Value::List(std::rc::Rc::new(ctx.list_values(raw, true)?))),
            4 => Some(Value::List(std::rc::Rc::new(ctx.list_values(raw, false)?))),
            _ => None,
        }
    };
    let Some(va) = to_value(ctx, a, meta & 7) else {
        return miss;
    };
    let Some(vb) = to_value(ctx, b, (meta >> 3) & 7) else {
        return miss;
    };
    let Some(nf) = crate::native::registry().get(id as usize) else {
        return miss;
    };
    let mut sink = String::new(); // pure natives never write output (analyze gates on nf.pure)
    let res = match nf.eval {
        crate::native::NativeEval::Pure(f) => f(&[va, vb], &mut sink),
        crate::native::NativeEval::Update(f) => f(&mut [va, vb]),
        crate::native::NativeEval::HigherOrder(_)
        | crate::native::NativeEval::Reflective(_)
        | crate::native::NativeEval::Capturing(_) => return miss,
    };
    let Ok(res) = res else {
        return miss; // native fault → the VM redo renders the canonical message
    };
    if meta & (1 << 9) != 0 {
        ctx.release(a);
    }
    if meta & (1 << 10) != 0 {
        ctx.release(b);
    }
    let value = match ((meta >> 6) & 7, res) {
        (0, Value::Int(n)) => n,
        (0, Value::Bool(bv)) => bv as i64,
        (2, v @ Value::Str(_)) => ctx.alloc(v),
        (3 | 4, v @ Value::List(_)) => ctx.alloc(v),
        _ => return miss, // repr mismatch: defensive, VM redo
    };
    UbMapGetRet { value, code: 0 }
}
