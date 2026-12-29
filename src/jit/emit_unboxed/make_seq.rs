//! `Op::MakeList` / `Op::MakeMap` — the sequence CONSTRUCTORS (M-Decomp from `verticals.rs`,
//! Invariant 13): element kinds select the flavor, the seal flattens an eligible list or map into
//! consecutive arena slots so the matching `Index` runs fully inline. Bodies moved verbatim.

use super::*;

/// `Op::MakeList(n)` — element kinds select the flavor (all-`Str` → `StrList` handle pushes,
/// all-`Int` → `IntList` raw i64 pushes, P-2c; all-`StrIntMap`/`IntList` → the handle-word
/// flavors, DEC-520; all-`IntSet` → [`arm_make_set_list`]); the seal flattens eligible lists into consecutive arena
/// slots (a FLAT handle) so `Index` runs fully inline.
pub(super) fn arm_make_list(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    n: usize,
) -> Result<(), JitError> {
    let d = kinds.len();
    if n > d {
        return Err(JitError::Codegen("unboxed MakeList underflow".to_string()));
    }
    // Element kinds select the flavor (mirrors the analyze arm): all-`Str` →
    // `StrList` (handle pushes), all-`Int` → `IntList` (raw i64 pushes, P-2c), all-map →
    // `MapList` (the map HANDLE words ride the raw-i64 path — never freed here: a flat map
    // word is bump-pinned, a boxed one safe-leaks until run end).
    let all_str = kinds[d - n..].iter().all(|k| matches!(k, Kind::Str(_)));
    let all_int = n > 0 && kinds[d - n..].iter().all(|k| *k == Kind::Int);
    let all_map = n > 0
        && kinds[d - n..]
            .iter()
            .all(|k| matches!(k, Kind::StrIntMap(_)));
    if n > 0 && kinds[d - n..].iter().all(|k| matches!(k, Kind::IntSet(_))) {
        return arm_make_set_list(b, ec, h, vars, fvars, kinds, n);
    }
    // DEC-520: all-`IntList` → `IntListList`. Same raw-i64 path as the map flavor — the
    // element words are int-list HANDLES, never freed here (a flat one is bump-pinned, a boxed
    // one safe-leaks until run end). NOT recursive: an `IntListList` element is not admitted.
    let all_intlist = n > 0 && kinds[d - n..].iter().all(|k| matches!(k, Kind::IntList(_)));
    if !(all_str || all_int || all_map || all_intlist) {
        return Err(JitError::Unsupported(format!(
            "unboxed MakeList element kinds {:?}",
            &kinds[d - n..]
        )));
    }
    let capv = b.ins().iconst(types::I64, n as i64);
    let call = b.ins().call(h.list_new, &[ec.ctx, capv]);
    let list_h = b.inst_results(call)[0];
    // Push elements bottom-up straight from their depth-indexed Variables (no pops —
    // the kind stack is truncated once below). An OWNED element is consumed (moved).
    for j in 0..n {
        let depth_j = d - n + j;
        let mut ev = b.use_var(vars[depth_j]);
        if all_map {
            // A list keeps no count of its maps, so it holds the form that is never freed.
            ev = emit_sealed_map(b, ec, h, ev, kinds[depth_j]);
        }
        let pc = if all_int || all_map || all_intlist {
            b.ins().call(h.list_push_int, &[ec.ctx, list_h, ev])
        } else {
            let freev = b
                .ins()
                .iconst(types::I64, kinds[depth_j].is_owned_handle() as i64);
            b.ins().call(h.list_push, &[ec.ctx, list_h, ev, freev])
        };
        let status = b.inst_results(pc)[0];
        let bad = b.ins().icmp_imm_s(IntCC::NotEqual, status, 0);
        ec.fault_if(b, bad, 5);
    }
    // Seal: all-short strings / all ints (incl. map words) flatten into consecutive arena
    // slots (a FLAT handle) so `Index` runs fully inline; anything else keeps the boxed handle.
    let sc = b.ins().call(h.list_seal, &[ec.ctx, list_h]);
    let sealed = b.inst_results(sc)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, sealed, 0);
    ec.fault_if(b, bad, 5);
    kinds.truncate(d - n);
    ub_push(
        b,
        vars,
        fvars,
        kinds,
        sealed,
        if all_int {
            Kind::IntList(Own::Owned)
        } else if all_map {
            Kind::MapList(Own::Owned)
        } else if all_intlist {
            Kind::IntListList(Own::Owned)
        } else {
            Kind::StrList(Own::Owned)
        },
    )
}

/// `Op::MakeMap(n)` — validates the 2n-operand key/value tail, accumulates pairs through the
/// scratch list allocator, then seals: an all-short-key int map flattens into arena slot PAIRS
/// (a `SLOT|FLAT` handle) so lookup runs fully inline.
pub(super) fn arm_make_map(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    n: usize,
) -> Result<(), JitError> {
    let d = kinds.len();
    if 2 * n > d {
        return Err(JitError::Codegen("unboxed MakeMap underflow".to_string()));
    }
    // Validate the 2n-operand tail alternates key (Str) / value (Int) BEFORE emitting
    // (mirrors the analyze arm exactly).
    for j in 0..n {
        let (kk, vk) = (kinds[d - 2 * n + 2 * j], kinds[d - 2 * n + 2 * j + 1]);
        if !matches!(kk, Kind::Str(_)) || vk != Kind::Int {
            return Err(JitError::Unsupported(format!(
                "unboxed MakeMap pair kinds ({kk:?} => {vk:?})"
            )));
        }
    }
    if n <= SMALL_MAP_PAIRS {
        return arm_small_map_literal(b, ec, h, vars, fvars, kinds, n);
    }
    // Scratch: an untagged list accumulating k1,v1,…  (reuses the list allocator).
    let capv = b.ins().iconst(types::I64, 2 * n as i64);
    let call = b.ins().call(h.list_new, &[ec.ctx, capv]);
    let map_h = b.inst_results(call)[0];
    for j in 0..n {
        let kd = d - 2 * n + 2 * j;
        let kv = b.use_var(vars[kd]);
        let vv = b.use_var(vars[kd + 1]);
        let freev = b
            .ins()
            .iconst(types::I64, kinds[kd].is_owned_handle() as i64);
        let pc = b
            .ins()
            .call(h.map_push_pair, &[ec.ctx, map_h, kv, vv, freev]);
        let status = b.inst_results(pc)[0];
        let bad = b.ins().icmp_imm_s(IntCC::NotEqual, status, 0);
        ec.fault_if(b, bad, 5);
    }
    // Seal: dedup through the canonical `build_map` kernel; an all-short-key int map
    // flattens into arena slot PAIRS (a `SLOT|FLAT` handle) so lookup runs fully inline.
    let sc = b.ins().call(h.map_seal, &[ec.ctx, map_h]);
    let sealed = b.inst_results(sc)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, sealed, 0);
    ec.fault_if(b, bad, 5);
    kinds.truncate(d - 2 * n);
    ub_push(b, vars, fvars, kinds, sealed, Kind::StrIntMap(Own::Owned))
}

/// A map literal of a few pairs, their kinds already checked: the words go to the frame and one call builds the
/// map, sealed or small ([`rt_u_map_build`]).
fn arm_small_map_literal(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    n: usize,
) -> Result<(), JitError> {
    let from = kinds.len() - 2 * n;
    let bytes = (16 * n.max(1)) as u32;
    let ss = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, bytes, 3));
    let words = b.ins().stack_addr(types::I64, ss, 0);
    let mut free = 0;
    for (i, var) in vars[from..from + 2 * n].iter().enumerate() {
        let word = b.use_var(*var);
        b.ins()
            .store(MemFlagsData::new(), word, words, (8 * i) as i32);
        if i % 2 == 0 && kinds[from + i].is_owned_handle() {
            free |= 1 << (i / 2);
        }
    }
    let len = b.ins().iconst(types::I64, n as i64);
    let free = b.ins().iconst(types::I64, free);
    let call = b.ins().call(h.map_build, &[ec.ctx, words, len, free]);
    let map = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, map, 0);
    ec.fault_if(b, bad, 5);
    kinds.truncate(from);
    ub_push(b, vars, fvars, kinds, map, Kind::StrIntMap(Own::Owned))
}
