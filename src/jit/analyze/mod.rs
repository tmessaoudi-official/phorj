//! Kind-flow analysis for the UNBOXED path: compile-time operand kinds (`Kind`/`Own`),
//! provenance + range proofs, the depth-indexed stack model (`ub_push`/`ub_pop`), the per-leader
//! abstract-state pass (`unboxed_analyze`), and the unboxed op-subset collector.

use super::*;

mod borrows;
mod borrows_calls;
mod call_args;
pub(super) use borrows_calls::code_runs_before_store;
mod natives;
mod natives_map;
mod natives_set;
pub(super) use natives::*;
pub(super) use natives_map::*;
pub(super) use natives_set::*;
mod graph_info;
pub(in crate::jit) use graph_info::*;
mod inst_fields;
pub(super) use inst_fields::*;
mod kinds;
pub(super) use kinds::*;
mod lent;
mod runtime_class;
pub(super) use runtime_class::*;
mod this_take;
pub(super) use this_take::*;
mod throws;
use throws::catch_entry;
pub(super) use throws::{handler_ranges, thrown_local, unknown_handler};

// ===========================================================================================
// Unboxed int codegen (slice u1) — the ~2×-over-php path. Operands are compile-time SSA `i64`
// values (NO boxed `Vec<Value>`, NO per-op `extern "C"` helper call); native `iadd`/`icmp`/etc. run
// in registers. The boxed path above stays as the byte-identity ORACLE (unboxed ≡ boxed ≡ VM).
// ===========================================================================================

/// The FINAL per-slot param kinds of `fi` (usage proofs merged with the fixpoint's call-site
/// overrides) — the single source both the SIGNATURE builder and every CALL SITE derive the
/// ABI from: a `Dyn` param crosses as TWO i64 words (payload, tag), everything else as one.
pub(super) fn abi_param_kinds(
    program: &BytecodeProgram,
    info: &UbGraphInfo,
    fi: usize,
) -> Vec<Kind> {
    let proven = unboxed_proven_param_kinds(program, fi);
    info.param_kinds(fi, &proven, &program.functions[fi])
}

/// Can `k` be a member of a tagged Dyn cell (the scalar union families)?
fn is_dynable(k: &Kind) -> bool {
    matches!(k, Kind::Int | Kind::Float | Kind::Bool | Kind::Str(_))
}

/// Kinds that cannot cross a call boundary as an argument (`Op::Call` + `Op::CallMethod`, one
/// predicate for both). [`Kind::Fn`] is deliberately absent and [`Kind::FnCap1`] present — see their
/// docs for why (DEC-445).
fn blocked_as_call_arg(k: &Kind) -> bool {
    k.is_handle() || *k == Kind::EnumInt || matches!(k, Kind::FnCap1(_))
}

/// Is `k` any list-family kind (for the DynList-refining join)?
fn is_list_kind(k: &Kind) -> bool {
    matches!(k, Kind::StrList(_) | Kind::IntList(_) | Kind::DynList(_))
}

/// The kind a FIELD READ pushes for a field of kind `fk` on a receiver whose compile-time
/// ownership is `receiver_owned`: Int loads a raw word; a HANDLE field (str/list/map) BORROWS
/// from a live receiver but TAKES the word from a dying OWNED temp (the kinded release skips
/// that field — else the returned handle would dangle). `None` = not a supported field kind.
pub(super) fn field_read_kind(fk: Kind, receiver_owned: bool) -> Option<Kind> {
    let own = if receiver_owned {
        Own::Owned
    } else {
        Own::Borrowed
    };
    match fk {
        Kind::Int => Some(Kind::Int),
        Kind::Str(_) => Some(Kind::Str(own)),
        Kind::StrList(_) => Some(Kind::StrList(own)),
        Kind::IntList(_) => Some(Kind::IntList(own)),
        Kind::StrIntMap(_) => Some(Kind::StrIntMap(own)),
        Kind::DynList(_) => Some(Kind::DynList(own)),
        _ => None,
    }
}

/// Element-wise kind-vector join with `Unknown` as BOTTOM (the fixpoint's first-pass
/// placeholder): `Unknown ⊔ K = K`, identical kinds join to themselves, two KNOWN kinds
/// disagreeing → `None` (a genuine conflict — no single static signature exists).
pub(super) fn join_unknown_bottom(a: &[Kind], b: &[Kind]) -> Option<Vec<Kind>> {
    if a.len() != b.len() {
        return None;
    }
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| match (x, y) {
            _ if x == y => Some(*x),
            (Kind::Unknown, k) => Some(*k),
            (k, Kind::Unknown) => Some(*k),
            // W7: a UNION-typed param's call sites GENUINELY disagree on a scalar family —
            // join to the TAGGED two-word Dyn (each site passes (payload, tag); the callee
            // dispatches at runtime). This is the sound form of what a silent unification
            // could not do. Dyn absorbs further scalar evidence idempotently.
            (Kind::Dyn, k) | (k, Kind::Dyn) if is_dynable(k) => Some(Kind::Dyn),
            (a2, b2) if is_dynable(a2) && is_dynable(b2) => Some(Kind::Dyn),
            // List-family join: mixed list evidence (an `[]` starts as flat-empty StrList;
            // a Dyn append produces DynList) refines toward the BOXED DynList — every list
            // consumer of a DynList word is boxed/kind-agnostic at runtime, so widening the
            // compile-time kind is sound.
            (Kind::DynList(_), k) | (k, Kind::DynList(_)) if is_list_kind(k) => {
                Some(Kind::DynList(Own::Owned))
            }
            // L2b: receiver-ownership MEET for `this` (sig slot 0) — Owned only when EVERY
            // call site passes an owned (dying) receiver; one borrowed site demotes the
            // whole method to the borrowed compile (the safe direction).
            (Kind::Inst(c1, o1), Kind::Inst(c2, o2)) if c1 == c2 => {
                let own = if *o1 == Own::Owned && *o2 == Own::Owned {
                    Own::Owned
                } else {
                    Own::Borrowed
                };
                Some(Kind::Inst(*c1, own))
            }
            _ => None,
        })
        .collect()
}

/// Provenance of an operand-stack entry for the provenance pre-pass ONLY (not codegen): `Param(slot)`
/// = a bare `GetLocal(slot)` result; `Other` = anything else (a `Const`, an arithmetic/comparison
/// result, a call result).
#[derive(Clone, Copy)]
pub(super) enum Prov {
    Param(usize),
    Other,
}

/// Which param slots are provably plain values AND their kind: declared `int`, `float` or `bool`, or `Some(Int)` if consumed (while still a bare
/// `GetLocal`) by an int-arith op (`AddI`/`SubI`/`MulI`/`DivI`/`RemI`/`Neg`), `Some(Float)` if consumed
/// by a float-arith op (`AddF`/`SubF`/`MulF`/`DivF`); the compiler emits each family ONLY for its
/// operand type. `None` = unprovable (falls back to `Unknown`). This lets a bare-param `Return` (e.g.
/// `fib`'s base case `return n`, or a float leaf's `return x`) type WITHOUT a declared-type source. It
/// MUST be a separate pre-pass: the
/// base-case `return n` can PRECEDE the `n - 1` (`SubI`) that proves `n` int, so a single forward pass
/// would reject it. SOUND and one-directional — a slot is marked only on hard evidence; imprecision
/// (a missed mark) only over-rejects (falls back), never mis-accepts. The operand stack is cleared at
/// terminators so no provenance leaks across a basic-block boundary; `self.arity` args are popped for
/// a `Call` (u2a calls are self-recursive, so the callee arity equals this function's).
pub(super) fn unboxed_proven_param_kinds(
    program: &BytecodeProgram,
    func_idx: usize,
) -> Vec<Option<Kind>> {
    let func = &program.functions[func_idx];
    let code = &func.chunk.code;
    let reach = reachable(code);
    // What the declaration says outright (`Function::param_scalars`).
    let mut proven: Vec<Option<Kind>> = (0..func.arity).map(|s| declared_kind(func, s)).collect();
    let mark = |proven: &mut Vec<Option<Kind>>, p: Prov, k: Kind| {
        if let Prov::Param(slot) = p {
            if slot < proven.len() {
                // A param has exactly one static type (the checker), so int- and float-proof can never
                // conflict on the same slot; the assignment is unambiguous.
                proven[slot] = Some(k);
            }
        }
    };
    let mut stack: Vec<Prov> = Vec::new();
    for (ip, op) in code.iter().enumerate() {
        if !reach[ip] {
            continue;
        }
        match op {
            Op::GetLocal(slot) => stack.push(Prov::Param(*slot)),
            Op::Const(_) => stack.push(Prov::Other),
            Op::AddI
            | Op::SubI
            | Op::MulI
            | Op::DivI
            | Op::RemI
            | Op::BitAnd
            | Op::BitOr
            | Op::BitXor
            | Op::Shl
            | Op::Shr => {
                for _ in 0..2 {
                    let p = stack.pop().unwrap_or(Prov::Other);
                    mark(&mut proven, p, Kind::Int);
                }
                stack.push(Prov::Other);
            }
            Op::AddF | Op::SubF | Op::MulF | Op::DivF => {
                // Float arith (the compiler emits these ONLY for float operands) proves a bare-param
                // operand `float` — so a float leaf's bare-param `return x` types as Float.
                for _ in 0..2 {
                    let p = stack.pop().unwrap_or(Prov::Other);
                    mark(&mut proven, p, Kind::Float);
                }
                stack.push(Prov::Other);
            }
            // `~` takes an int only, unlike `Neg` below.
            Op::BitNot => {
                let p = stack.pop().unwrap_or(Prov::Other);
                mark(&mut proven, p, Kind::Int);
                stack.push(Prov::Other);
            }
            // `Neg` is emitted for int AND float operands (`src/chunk/op.rs`: "int or float"), so the op
            // proves nothing: marking a bare param `Int` read a float param's bits as an int
            // (JIT-NEG-FLOAT-AS-INT, deep review 2026-12-09).
            Op::Neg => {
                stack.pop();
                stack.push(Prov::Other);
            }
            Op::Not => {
                stack.pop();
                stack.push(Prov::Other);
            }
            Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                stack.pop();
                stack.pop();
                stack.push(Prov::Other);
            }
            Op::Call(_) => {
                // A call consumes the callee's args (whose count we don't track here) and yields a
                // result. Clear conservatively: losing provenance for operands below the args only
                // over-rejects (a missed mark), never mis-marks — and the call result is `Other`.
                stack.clear();
                stack.push(Prov::Other);
            }
            // A bare param feeding `MakeInstance` or `MakeEnum` is left UNPROVEN by the op: ctor field values
            // may be handles (W-slices 3+4), and an enum payload may be declared `float`, `bool` or
            // `string` (the descriptor carries the arity, not the payload type). The call-site
            // override (`param_over`) supplies the param's true kind, and the enum emit gate still
            // admits only an `Int` payload. Stamping `Int` here forged that kind: a `float` payload
            // printed its bits as an int (JIT-ENUM-PAYLOAD-AS-INT, deep review 2026-12-09), and an
            // Int-placeholder poisoned the fixpoint recordings (the union-param hazard).
            Op::MakeInstance(cidx) => {
                for _ in 0..program.class_descs[*cidx].fields.len() {
                    stack.pop();
                }
                stack.push(Prov::Other);
            }
            Op::MakeEnum(idx) => {
                for _ in 0..program.enum_descs[*idx].arity {
                    stack.pop();
                }
                stack.push(Prov::Other);
            }
            // Method/closure calls: args may be handles now (W-slice 4) — leave bare params
            // UNPROVEN (call-site overrides supply the kinds); the receiver / callee cell is
            // popped unmarked (it is an instance / fn value, not an int).
            Op::CallMethod(_, argc) => {
                for _ in 0..*argc {
                    stack.pop();
                }
                stack.pop();
                stack.push(Prov::Other);
            }
            Op::CallValue(argc) => {
                for _ in 0..*argc {
                    stack.pop();
                }
                stack.pop();
                stack.push(Prov::Other);
            }
            // A native consumes its args and yields a result: modelled so a param read BEFORE it keeps
            // its provenance (`x * (n as float)` proves `x` Float). It never marks its own args.
            Op::CallNative(_, argc) => {
                for _ in 0..*argc {
                    stack.pop();
                }
                stack.push(Prov::Other);
            }
            Op::JumpIfFalse(_) => {
                stack.pop();
                stack.clear();
            }
            Op::Jump(_) | Op::Return => stack.clear(),
            _ => stack.clear(),
        }
    }
    proven
}

/// Range-analysis pre-pass (docs/plans/perf-wave.plan.md): which `AddI` ops are PROVABLY-no-overflow
/// induction-variable increments, so `build_body_unboxed` can emit a plain wrapping-free `iadd` (no
/// `sadd_overflow`, no sticky accumulation) for them — the lever that lets a counted-loop's counter
/// stop paying for an overflow guard the VM would never actually fault on. Returns a `Vec<bool>` indexed
/// by ip (`true` = proven safe). SOUND + CONSERVATIVE: an unprovable op stays `false` (keeps the guard);
/// imprecision (a missed mark) only over-keeps a guard (a perf miss), never mis-accepts (a miscompile).
///
/// An `AddI` at ip `k` is proven iff ALL of these hold (positive conjunction — any doubt fails closed):
///  1. **shape** `GetLocal(s); Const(Int 1); AddI; SetLocal(s)` at `[k-2 ..= k+1]` (step `+1`, same slot `s`);
///  2. **single writer** — slot `s` has EXACTLY ONE reachable `SetLocal(s)` in the function (this one), so
///     `s` cannot be mutated between the guard and the increment (its other def is the pre-loop init);
///  3. **guarded** — the increment's innermost enclosing loop's header `H` (target of a backward branch
///     at `e`, `H < k < e`) LEADS with the strict-`<` guard on `s`: `code[H]==GetLocal(s)`,
///     `code[H+1] ∈ {GetLocal, Const(Int)}`, `code[H+2]==Lt`, `code[H+3]==JumpIfFalse(x)` with `x > e`
///     (the loop exit is forward, past the back-edge);
///  4. **not nested** — the guarded body `[H, e]` contains exactly ONE backward branch (this one), so the
///     counter is re-checked every iteration (rules out the inner-loop-runs-unbounded-for-fixed-`s` trap).
///
/// SOUNDNESS: the header guard `s < V` (signed `Lt`, `s` the LEFT/deeper operand — condition 3 keys off
/// `code[H]==GetLocal(s)`, so ONLY that orientation is accepted, never `V < s`) gives `s ≤ V-1 ≤
/// i64::MAX-1` whenever the body runs; single-writer (condition 2) keeps `s` unchanged from the guard to
/// the increment ⇒ `s+1 ≤ i64::MAX`, no overflow. The bound `V` is irrelevant to the proof (any i64
/// works), so it is not analyzed. The one place a bug flips safe→unsound is the guard↔increment link
/// (conditions 3+4); everywhere else a bug degrades to a missed mark (safe).
pub(super) fn range_proven_ops(
    func: &crate::chunk::Function,
    depth_at: Option<&[Option<usize>]>,
) -> Vec<bool> {
    let code = &func.chunk.code;
    let n = code.len();
    let reach = reachable(code);
    let mut proven = vec![false; n];

    // All reachable backward branches as `(source e, target/header H)`, H < e.
    let backs: Vec<(usize, usize)> = code
        .iter()
        .enumerate()
        .filter(|&(ip, _)| reach[ip])
        .filter_map(|(ip, op)| match op {
            Op::Jump(t) | Op::JumpIfFalse(t) if *t < ip => Some((ip, *t)),
            _ => None,
        })
        .collect();

    for k in 0..n {
        if !reach[k] || !matches!(code[k], Op::AddI) || k < 2 || k + 1 >= n {
            continue;
        }
        // (1) shape `GetLocal(s); Const(Int 1); AddI; SetLocal(s)`.
        let s = match code[k - 2] {
            Op::GetLocal(s) => s,
            _ => continue,
        };
        let is_one = matches!(code[k - 1], Op::Const(ci)
            if matches!(func.chunk.consts.get(ci), Some(Value::Int(1))));
        if !is_one || !matches!(code[k + 1], Op::SetLocal(t) if t == s) {
            continue;
        }
        // (2) single writer: exactly one reachable SetLocal(s) (this one).
        let writers = code
            .iter()
            .enumerate()
            .filter(|&(ip, op)| reach[ip] && matches!(op, Op::SetLocal(t) if *t == s))
            .count();
        if writers != 1 {
            continue;
        }
        // Innermost enclosing loop: exactly one backward branch (e, H) with H < k < e. Zero → not in a
        // loop; more than one → nested loops around k (fail closed — this slice does not prove nested).
        let enclosing: Vec<(usize, usize)> = backs
            .iter()
            .copied()
            .filter(|&(e, h)| h < k && k < e)
            .collect();
        if enclosing.len() != 1 {
            continue;
        }
        let (e, h) = enclosing[0];
        // (4) not nested: the ONLY backward branch whose source lies in [H, e] is this one.
        if backs.iter().any(|&(e2, _)| e2 != e && h <= e2 && e2 <= e) {
            continue;
        }
        // (3) header H leads with the strict-`<` guard on `s`:
        //   GetLocal(s); {GetLocal(_) | Const(Int _)}; Lt; JumpIfFalse(x)  with x > e (forward exit).
        if h + 3 >= n {
            continue;
        }
        let head_slot_ok = matches!(code[h], Op::GetLocal(g) if g == s);
        let bound_ok = matches!(code[h + 1], Op::GetLocal(_))
            || matches!(code[h + 1], Op::Const(ci)
                if matches!(func.chunk.consts.get(ci), Some(Value::Int(_))));
        if !(head_slot_ok && bound_ok && matches!(code[h + 2], Op::Lt)) {
            continue;
        }
        if !matches!(code[h + 3], Op::JumpIfFalse(x) if x > e) {
            continue;
        }
        proven[k] = true;
    }

    // P-2c: prove `RemI` by a POSITIVE power-of-two const with a provably NON-NEGATIVE dividend —
    // then `x % 2^m ≡ x & (2^m - 1)` EXACTLY (truncated rem of a non-negative by a positive), and
    // both fault conditions (mod-zero, MIN % -1) are impossible, so the emitter may use a single
    // `band` with no checks. Non-negativity proof for `GetLocal(s)`:
    //  - slot `s`'s entry-prefix initializer is a const int ≥ 0 (see `entry_prefix_const_inits`);
    //  - every reachable `SetLocal(s)` writer is a PROVEN induction increment (`proven[w-1]` — the
    //    AddI pass above), so `s` only ever grows and (per that proof) never overflows;
    //    zero writers is also fine (a constant slot);
    //  - the slot is never popped after the prefix: the operand stack stays deeper than `s` at every
    //    reachable op past the prefix (`depth_at`, the analyze walk's per-op depth). A declaration
    //    initializes its position by a bare PUSH, not a `SetLocal`, so once a block-scoped local dies
    //    a later declaration can reuse its position with a value neither check above sees (`{ int a
    //    = 0; … } int b = n - 10; b % 4` printed 1 for -3: JIT-MOD-BAND-SLOT-REUSE, 2026-12-09).
    //    Without `depth_at` (a structural unit test) no `RemI` is proven.
    // Any miss degrades to the checked `srem` path (safe).
    let inits = entry_prefix_const_inits(func, &reach);
    let prefix_end = {
        let is_leader = leaders(code, &reach, &func.chunk.consts);
        (1..n).find(|&ip| is_leader[ip]).unwrap_or(n)
    };
    let slot_never_popped = |s: usize| -> bool {
        let Some(depths) = depth_at else {
            return false;
        };
        (prefix_end..n)
            .all(|ip| !reach[ip] || matches!(depths.get(ip).copied().flatten(), Some(d) if d > s))
    };
    for k in 0..n {
        if !reach[k] || !matches!(code[k], Op::RemI) || k < 2 {
            continue;
        }
        let s = match code[k - 2] {
            Op::GetLocal(s) => s,
            _ => continue,
        };
        let pow2 = matches!(code[k - 1], Op::Const(ci)
            if matches!(func.chunk.consts.get(ci), Some(Value::Int(c)) if *c > 0 && (c & (c - 1)) == 0));
        if !pow2 {
            continue;
        }
        // MSRV 1.74: `Option::is_none_or` is 1.82+ — use `matches!` for the "known ≥ 0" test.
        if !matches!(inits.get(s).copied().flatten(), Some(v) if v >= 0) {
            continue;
        }
        let writers_ok = code.iter().enumerate().all(|(ip, op)| {
            !(reach[ip] && matches!(op, Op::SetLocal(t) if *t == s))
                || (ip >= 1 && matches!(code[ip - 1], Op::AddI) && proven[ip - 1])
        });
        if writers_ok && slot_never_popped(s) {
            proven[k] = true;
        }
    }
    proven
}

/// The provable CONST-INT value of each frame slot at the end of the function's straight-line
/// entry prefix (before the first block leader): slots are frame-stack positions, so the prefix's
/// stack simulation identifies each declaration's initializer. Params and anything non-const or
/// past an unmodeled op are `None` (sound: a missed init only under-proves). Only ops the unboxed
/// collector admits are modeled; any other op ends the scan.
fn entry_prefix_const_inits(func: &crate::chunk::Function, reach: &[bool]) -> Vec<Option<i64>> {
    let code = &func.chunk.code;
    let is_leader = leaders(code, reach, &func.chunk.consts);
    let mut st: Vec<Option<i64>> = vec![None; func.arity];
    for (ip, op) in code.iter().enumerate() {
        if ip > 0 && is_leader[ip] {
            break;
        }
        match op {
            Op::Const(ci) => st.push(match func.chunk.consts.get(*ci) {
                Some(Value::Int(v)) => Some(*v),
                _ => None,
            }),
            Op::GetLocal(s) => st.push(st.get(*s).copied().flatten()),
            Op::SetLocal(s) => {
                let v = st.pop().flatten();
                if let Some(slot) = st.get_mut(*s) {
                    *slot = v;
                }
            }
            Op::MakeList(n) => {
                st.truncate(st.len().saturating_sub(*n));
                st.push(None);
            }
            Op::MakeMap(n) => {
                st.truncate(st.len().saturating_sub(2 * n));
                st.push(None);
            }
            Op::Concat(n) => {
                st.truncate(st.len().saturating_sub(*n));
                st.push(None);
            }
            Op::AddI
            | Op::SubI
            | Op::MulI
            | Op::DivI
            | Op::RemI
            | Op::BitAnd
            | Op::BitOr
            | Op::BitXor
            | Op::Shl
            | Op::Shr
            | Op::AddF
            | Op::SubF
            | Op::MulF
            | Op::DivF
            | Op::Eq
            | Op::Ne
            | Op::Lt
            | Op::Gt
            | Op::Le
            | Op::Ge
            | Op::Index => {
                st.truncate(st.len().saturating_sub(2));
                st.push(None);
            }
            Op::Neg | Op::Not | Op::BitNot => {
                st.pop();
                st.push(None);
            }
            Op::Pop => {
                st.pop();
            }
            _ => break, // unmodeled op: stop (later slots stay unproven — sound)
        }
    }
    st
}

/// Push an SSA value + its kind onto the unboxed operand stack, which is realized as depth-indexed
/// Cranelift `Variable`s (`vars[depth]`): the value is stored with `def_var` (cranelift turns
/// within-block def/use into plain SSA and inserts phis at merges / loop back-edges), the kind is
/// tracked compile-time in `kinds` (whose length IS the current depth). Fails `Codegen` if the depth
/// exceeds the pre-declared `max_depth` (an abstract-interp miscount — the actual bug, never silent).
pub(super) fn ub_push(
    b: &mut FunctionBuilder,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    v: ClValue,
    k: Kind,
) -> Result<(), JitError> {
    let d = kinds.len();
    // Dual-space: a Float value lives in the F64 space (`fvars`) so a loop-carried float stays in an
    // XMM register across the back-edge — no per-iteration GPR↔XMM bitcast (the floatmul 4.5× root
    // cause, docs/plans/perf-wave.plan.md). Int/Bool/Unknown live in the I64 space (`vars`). The two
    // spaces share the depth index; `kinds` selects which is live at each depth (edge-consistency
    // enforced by `unboxed_analyze`, so a given depth is never both spaces at one program point).
    let space = if k == Kind::Float { fvars } else { vars };
    let var = *space.get(d).ok_or_else(|| {
        JitError::Codegen(format!(
            "unboxed: stack depth {d} exceeds max {}",
            space.len()
        ))
    })?;
    b.def_var(var, v);
    kinds.push(k);
    Ok(())
}

/// Pop the top of the depth-indexed operand stack, returning its SSA value (`use_var`) + tracked kind.
pub(super) fn ub_pop(
    b: &mut FunctionBuilder,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(ClValue, Kind), JitError> {
    let k = kinds
        .pop()
        .ok_or_else(|| JitError::Codegen("unboxed: operand stack underflow".to_string()))?;
    let d = kinds.len();
    // Dual-space (see `ub_push`): read from the space matching the popped entry's kind.
    let space = if k == Kind::Float { fvars } else { vars };
    Ok((b.use_var(space[d]), k))
}

/// Forward CFG pass computing the abstract operand-stack KINDS at every block leader for the unboxed
/// path, plus the maximum stack depth (for `Variable` pre-declaration). Mirrors codegen's per-op stack
/// effects EXACTLY (a `Call` pops the callee arity + pushes `Int`; `GetLocal(slot)` DUPs slot `slot`'s
/// kind; `SetLocal(slot)` writes it; comparisons/`Not` push `Bool`, arithmetic pushes `Int`).
///
/// This REPLACES the old "empty-at-leaders" invariant. Because a local is a frame-stack position (a
/// declaration leaves its initializer on the stack, no `SetLocal`), the stack is NOT empty at a leader
/// once any local is live; instead every edge into a leader must carry the SAME `(depth, kinds)`. The
/// pass records a leader's state on first arrival and ASSERTS a match on every later edge (the if/else
/// merge, the loop back-edge); a mismatch — or a stack underflow / write past the top — returns
/// `Unsupported` (VM fallback), never a miscompile. Only the compile-time kinds+depth are checked here;
/// the VALUES are carried by the depth-indexed Variables, whose phis Cranelift inserts on its own.
/// Per-ip abstract operand-stack KINDS at each block leader (`None` = not a leader / unreached).
pub(super) type LeaderStates = Vec<Option<Vec<Kind>>>;

/// `unboxed_analyze`'s result: the per-leader states, the max stack depth, the function's
/// return kind (`None` when no reachable `Return` produced one), and the statically-resolved
/// `CallMethod` sites `(target fn, receiver class)` — the graph fixpoint's discovery feed.
/// `unboxed_analyze`'s result bundle.
pub(super) struct UbAnalysis {
    pub(super) leader_state: LeaderStates,
    pub(super) max_depth: usize,
    /// The function's return kind (`None` when no reachable `Return` produced one).
    pub(super) ret_kind: Option<Kind>,
    /// Operand-stack depth before each reachable op (`accumulator_site`'s positional input).
    pub(super) depth_at: Vec<Option<usize>>,
}

/// Cross-function facts DISCOVERED during an analyze walk, harvested through a `&mut` OUT
/// param so facts recorded BEFORE a held-`Unsupported` failure survive it — the fixpoint's
/// escape from chicken-egg deadlocks (a caller records its ctor call signature even though
/// its own analysis then fails on a not-yet-known method return; the ctor's next round then
/// has its param kinds). Every recorded fact was validated by the sound walk prefix; merge
/// rules are idempotent, so leader re-walk duplicates are harmless.
#[derive(Default)]
pub(super) struct UbDiscovery {
    /// Statically-resolved `CallMethod` sites `(target fn, receiver class)`.
    pub(super) method_calls: Vec<(usize, usize)>,
    /// Observed `MakeInstance` field-kind signatures `(class, kinds as inst_fields.rs numbers them)`.
    pub(super) inst_fields: Vec<(usize, Vec<Kind>)>,
    /// Observed CALL argument signatures for calls passing handle args `(callee, arg kinds
    /// in declaration order, ownership-normalized)`.
    pub(super) call_sigs: Vec<(usize, Vec<Kind>)>,
    /// The same signatures with every kind as the walk has it ([`UbGraphInfo::settle_unknown_args`]).
    pub(super) crossed: Vec<(usize, Vec<Kind>)>,
    /// Classes observed at `Throw` sites — merged into the graph-wide thrown-class singleton.
    pub(super) throw_classes: Vec<usize>,
}

/// Detect the FUSED-ACCUMULATOR shape at a Concat(2) site: GetLocal(s); ..rhs..; Concat(2);
/// SetLocal(s) all inside ONE basic block, where the lhs cell is the untouched GetLocal(s)
/// copy and s is not rewritten in between. The peephole lets emit treat the borrow as
/// CONSUMED (s's old value dies at the immediately-following SetLocal) - which is what
/// unlocks the helper's in-place append. Purely positional: depth_at (the analyze walk's
/// per-ip depth) locates the pusher of the lhs cell; liveness (the cell never popped) and
/// interference (no SetLocal(s)) are re-checked op-by-op. Returns the slot s.
/// Per-PARAM "single-use move" eligibility: param `p` is read by exactly ONE reachable
/// `GetLocal(p)` and never rewritten (`SetLocal(p)` count 0). Such a read can transfer the
/// param's OWNERSHIP (kind pushed Owned, the slot dies to `Unknown`) — how an owned string
/// argument flows through a ctor into an instance field without borrow aliasing. A read inside a
/// `try` never moves: a later throw enters the `catch` with the slot, which must still hold its word.
/// Pure count — analyze and emit recompute it identically.
pub(super) fn single_use_params(func: &crate::chunk::Function) -> Vec<bool> {
    let code = &func.chunk.code;
    let reach = reachable(code);
    let mut gets = vec![0usize; func.arity];
    let mut sets = vec![0usize; func.arity];
    let Some(handler_at) = handler_ranges(code) else {
        return vec![false; func.arity];
    };
    let mut in_try = vec![false; func.arity];
    for (ip, op) in code.iter().enumerate() {
        if !reach[ip] {
            continue;
        }
        match op {
            Op::GetLocal(s) if *s < func.arity => {
                gets[*s] += 1;
                in_try[*s] |= handler_at[ip].is_some();
            }
            Op::SetLocal(s) if *s < func.arity => sets[*s] += 1,
            _ => {}
        }
    }
    (0..func.arity)
        .map(|p| gets[p] == 1 && sets[p] == 0 && !in_try[p])
        .collect()
}

/// L2a: is the operand at `ip` a MOVABLE dying-local element for the str accumulator arm?
/// True when `ip-1` is `GetLocal(v)` of a NON-PARAM local read exactly once and never
/// rewritten (the qualify-loop `q` shape: declared afresh per iteration, read only as the
/// append element, its cell scope-popped before the back edge) that OWNS its word: a copy
/// (`string t = a;`) has none to give. The arm then treats the borrowed word as CONSUMED and voids slot `v` — the later `Pop` pops an `Unknown` cell
/// (no release), and any shape that instead carries the voided slot to a merge declines at
/// `join_kind(Unknown, ⊥) = None` (fail closed — this is deliberately SITE-LOCAL so the
/// blanket-widening regression cannot recur: no other consumer's kind stream changes).
/// Returns the source slot.
pub(super) fn movable_dying_elem(
    func: &crate::chunk::Function,
    ip: usize,
    kinds: &[Kind],
) -> Option<usize> {
    let code = &func.chunk.code;
    let Some(Op::GetLocal(v)) = ip.checked_sub(1).and_then(|p| code.get(p)) else {
        return None;
    };
    let owns = matches!(
        kinds.get(*v),
        Some(Kind::Str(Own::Owned | Own::ConstBorrow))
    );
    if *v < func.arity || !owns {
        return None; // params take the standard single-use path
    }
    let reach = reachable(code);
    let mut gets = 0usize;
    let mut sets = 0usize;
    for (i, op) in code.iter().enumerate() {
        if !reach[i] {
            continue;
        }
        match op {
            Op::GetLocal(s) if s == v => gets += 1,
            Op::SetLocal(s) if s == v => sets += 1,
            _ => {}
        }
    }
    (gets == 1 && sets == 0).then_some(*v)
}

pub(super) fn accumulator_site(
    code: &[Op],
    depth_at: &[Option<usize>],
    is_leader: &[bool],
    ip: usize,
) -> Option<usize> {
    let Some(Op::SetLocal(s)) = code.get(ip + 1) else {
        return None;
    };
    // The SetLocal must be same-block (a jump target between the two would observe the
    // un-fused intermediate state).
    if is_leader.get(ip + 1).copied().unwrap_or(true) {
        return None;
    }
    let d = depth_at.get(ip).copied().flatten()?;
    if d < 2 {
        return None;
    }
    let lhs_index = d - 2;
    let mut j = ip;
    loop {
        if j == 0 {
            return None;
        }
        j -= 1;
        let dj = depth_at.get(j).copied().flatten()?;
        let dj1 = depth_at.get(j + 1).copied().flatten()?;
        if dj == lhs_index && dj1 == lhs_index + 1 {
            // code[j] pushed the lhs cell. It must be the untouched borrow of s.
            let Op::GetLocal(src) = code[j] else {
                return None;
            };
            if src != *s {
                return None;
            }
            // Interference: s must not be rewritten between the borrow and the SetLocal.
            for op in &code[j + 1..ip] {
                if matches!(op, Op::SetLocal(x) if x == s) {
                    return None;
                }
            }
            return Some(*s);
        }
        // The cell was popped (or never live) below this point - not the accumulator shape.
        // `dj1 <= lhs_index + 1` also rejects any intermediate op whose post-boundary lands
        // BACK at the cell's height: a pop-then-repush (e.g. the inner Concat of
        // `s = s + A + B`) replaces the cell's VALUE at the same depth, so the value at
        // `lhs_index` when `ip` runs is NOT the untouched borrow of `s` — treating that as
        // an in-place append leaks the accumulator record the local still owns (the
        // SetLocal old-release is elided on proven sites).
        if dj <= lhs_index || dj1 <= lhs_index + 1 {
            return None;
        }
        // Hit the block leader without finding the pusher.
        if is_leader[j] {
            return None;
        }
    }
}

/// CHAIN-ACCUMULATOR site (`s = s + A + B + …`) — the multi-append generalization of
/// [`accumulator_site`] for `Concat(2)` left-spines. Returns `Some((slot, is_last))` when
/// `ip` is ANY concat in a spine that (a) roots at the untouched borrow `GetLocal(s)`,
/// (b) terminates in a same-block `SetLocal(s)`, (c) contains no other read/write of `s`
/// and no jump target, and (d) every op landing back at the cell's stack height is another
/// binary concat (a pop-then-repush by anything else REPLACES the cell — the exact hole the
/// tightened `accumulator_site` rejects). Every chain position derives root/terminator from
/// the same span, so all positions agree — a partial fusion (one concat in-place, another
/// boxed, the SetLocal old-release half-elided) is structurally impossible. `is_last` is
/// true for the concat directly before the `SetLocal` (that one stores + fuses the store).
pub(super) fn accumulator_chain(
    code: &[Op],
    depth_at: &[Option<usize>],
    is_leader: &[bool],
    ip: usize,
) -> Option<(usize, bool)> {
    if !matches!(code.get(ip), Some(Op::Concat(2))) {
        return None;
    }
    let d = depth_at.get(ip).copied().flatten()?;
    if d < 2 {
        return None;
    }
    let lhs_index = d - 2;
    // Backward: find the root pusher of the cell, walking THROUGH chain links.
    let mut j = ip;
    let root = loop {
        if j == 0 {
            return None;
        }
        j -= 1;
        let dj = depth_at.get(j).copied().flatten()?;
        let dj1 = depth_at.get(j + 1).copied().flatten()?;
        if dj == lhs_index && dj1 == lhs_index + 1 {
            break j; // the plain push that created the cell
        }
        if dj1 == lhs_index + 1 {
            // Landed back at the cell's height: only a binary-concat chain link may.
            if !matches!(code[j], Op::Concat(2)) || dj != lhs_index + 2 {
                return None;
            }
        } else if dj <= lhs_index {
            return None;
        }
        if is_leader[j] {
            return None;
        }
    };
    let Op::GetLocal(s) = code[root] else {
        return None;
    };
    // Forward from the borrow: validate the WHOLE span (identical for every position).
    let mut k = root + 1;
    let term = loop {
        if k >= code.len() || is_leader[k] {
            return None;
        }
        let dk = depth_at.get(k).copied().flatten()?;
        match &code[k] {
            Op::SetLocal(x) if *x == s => {
                if dk != lhs_index + 1 {
                    return None; // must store the chain value itself
                }
                break k;
            }
            Op::SetLocal(x) | Op::GetLocal(x) if *x == s => return None, // interference
            _ => {}
        }
        let dk1 = depth_at.get(k + 1).copied().flatten()?;
        if dk <= lhs_index || dk1 <= lhs_index {
            return None; // the cell died before the store
        }
        if dk1 == lhs_index + 1 && !(matches!(code[k], Op::Concat(2)) && dk == lhs_index + 2) {
            return None; // a non-chain op landed at the cell's height (cell replaced)
        }
        k += 1;
    };
    (root < ip && ip < term).then_some((s, ip + 1 == term))
}

pub(super) fn unboxed_analyze(
    program: &BytecodeProgram,
    func_idx: usize,
    param_kinds: &[Kind],
    info: &UbGraphInfo,
    disc: &mut UbDiscovery,
) -> Result<UbAnalysis, JitError> {
    info.placeholder_read.set(false);
    let code = &program.functions[func_idx].chunk.code;
    let consts = &program.functions[func_idx].chunk.consts;
    let n = code.len();
    let reach = reachable(code);
    let is_leader = leaders(code, &reach, consts);
    // L2b: the field-TAKE mask for an owned-`this` method (None otherwise) — shared with
    // the emit dispatch (same function, same inputs: mirror-safe by construction).
    let this_taken: Option<Vec<Option<usize>>> = match param_kinds.first() {
        Some(Kind::Inst(c, Own::Owned)) => Some(owned_this_taken_fields(program, func_idx, *c)),
        _ => None,
    };

    let mut leader_state: LeaderStates = vec![None; n];
    let mut max_depth = param_kinds.len();
    // The function's return kind (all reachable `Return`s must agree, instance returns
    // normalized to `Owned`) + the statically-resolved `CallMethod` sites discovered
    // (`(target fn, receiver class)`) — the fixpoint's discovery feed.
    let mut ret_kind: Option<Kind> = None;
    // A `PushHandler` hit before the graph's thrown class was known — the walk CONTINUES (or the
    // fixpoint deadlocks) and the held error fires at the end instead.
    let mut pad_deferred = false;
    // A unique read of an Owned-handle param TRANSFERS ownership and kills the slot.
    let single_use = single_use_params(&program.functions[func_idx]);
    let mut borrows = borrows::Borrows::default();
    // Operand-stack depth BEFORE each reachable op (accumulator_site's positional input).
    // A leader re-walk (an ownership join) records the same depths - only kinds widen.
    let mut depth_at: Vec<Option<usize>> = vec![None; n];
    if n == 0 {
        return Ok(UbAnalysis {
            leader_state,
            max_depth,
            ret_kind,
            depth_at,
        });
    }
    // ip 0 (the entry leader) starts with the params on the stack: slots 0..arity at the frame base.
    leader_state[0] = Some(param_kinds.to_vec());
    let mut work = vec![0usize];

    // Which pad a throw at an ip enters, and how many cells it leaves below the thrown value.
    let handler_at = handler_ranges(code).ok_or_else(unknown_handler)?;
    let mut pad_height: Vec<usize> = vec![0; n];

    // Record/assert an edge carrying `out` into leader `target`; its first `kept` cells are the ones
    // on the stack now (all of them, but for a throw).
    let propagate = |borrows: &mut borrows::Borrows,
                     leader_state: &mut LeaderStates,
                     work: &mut Vec<usize>,
                     target: usize,
                     out: &[Kind],
                     kept: usize|
     -> Result<(), JitError> {
        borrows.leave_to(target, kept, out.len());
        match &leader_state[target] {
            None => {
                leader_state[target] = Some(out.to_vec());
                work.push(target);
            }
            Some(existing) if existing.as_slice() != out => {
                // Element-wise JOIN (see `join_kind`): the declaration-initialized accumulator
                // pattern merges a ConstBorrow entry edge with an Owned back edge — joined to
                // Owned (safe: releases are runtime-bit-gated). A widened state re-enqueues the
                // leader (the lattice is 2 levels deep per cell — converges immediately).
                if existing.len() != out.len() {
                    return Err(JitError::Unsupported(format!(
                        "unboxed: inconsistent operand stack depth at leader ip {target} ({existing:?} vs {out:?})"
                    )));
                }
                let joined: Option<Vec<Kind>> = existing
                    .iter()
                    .zip(out.iter())
                    .map(|(&a, &b)| join_kind(a, b))
                    .collect();
                let Some(joined) = joined else {
                    return Err(JitError::Unsupported(format!(
                        "unboxed: inconsistent operand stack at leader ip {target} ({existing:?} vs {out:?})"
                    )));
                };
                if joined.as_slice() != existing.as_slice() {
                    leader_state[target] = Some(joined);
                    work.push(target);
                }
            }
            Some(_) => {}
        }
        Ok(())
    };

    while let Some(l) = work.pop() {
        let mut kinds = leader_state[l]
            .clone()
            .expect("a queued leader always has a recorded state");
        borrows.enter(l, kinds.len());
        let mut ip = l;
        loop {
            depth_at[ip] = Some(kinds.len());
            let resolved =
                resolve_runtime_class_op(program, func_idx, &kinds, code, &is_leader, ip)?;
            let (at, before, mut field) = (ip, kinds.len(), None);
            match resolved.as_ref().map_or(&code[ip], |r| &r.op) {
                Op::Const(idx) => {
                    let v = program.functions[func_idx].chunk.consts.get(*idx);
                    kinds.push(
                        v.and_then(|v| const_kind(func_idx, *idx, v))
                            .ok_or_else(|| {
                                JitError::Unsupported(format!("unboxed analyze: Const {v:?}"))
                            })?,
                    );
                }
                // P-2a handle verticals — mirror build_body's stack effects exactly (default-deny on
                // any operand-kind mismatch: fall back to the VM, never mis-type a handle).
                Op::MakeList(n) => {
                    admit_make_list(&mut kinds, *n)?;
                }
                Op::MakeMap(n) => {
                    // The 2n operands are k1,v1,…,kn,vn (vn on top): pop value (Int) then key (Str),
                    // n times — anything else is default-denied (VM fallback).
                    for _ in 0..*n {
                        match kinds.pop() {
                            Some(Kind::Int) => {}
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed MakeMap value kind {other:?}"
                                )))
                            }
                        }
                        match kinds.pop() {
                            Some(Kind::Str(_)) => {}
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed MakeMap key kind {other:?}"
                                )))
                            }
                        }
                    }
                    kinds.push(Kind::StrIntMap(Own::Owned));
                }
                Op::Index if matches!(kinds.last(), Some(Kind::IterPtr)) => {
                    // Lever 3: `elems[j]` with a pointer cursor — ONE load (the loop guard is
                    // the bounds proof; the desugar never indexes past the cursor).
                    kinds.pop();
                    match kinds.pop() {
                        Some(Kind::IterEnd) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed: iter-cursor Index receiver {other:?} (desugar drift)"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::Index if admit_const_read(&mut kinds, false) => {}
                Op::Index => {
                    // The subscript kind selects the flavor: `Int` → list element (`Str` from a
                    // `StrList`, `Int` from an `IntList`), `Str` → string-keyed map value (`Int`).
                    // Mirrors build_body's dispatch exactly.
                    match kinds.pop() {
                        Some(Kind::Int) => match kinds.pop() {
                            Some(Kind::StrList(_)) => kinds.push(Kind::Str(Own::Owned)),
                            Some(Kind::IntList(_)) => kinds.push(Kind::Int),
                            // MapList element: the loaded word is runtime-guarded FLAT (immutable,
                            // bump-pinned — release no-ops), so an OWNED push is aliasing-safe.
                            Some(Kind::MapList(_)) => kinds.push(Kind::StrIntMap(Own::Owned)),
                            // One owner more for the element (`arm_index_set_list`).
                            Some(Kind::SetList(_)) => kinds.push(Kind::IntSet(Own::Owned)),
                            // DEC-520: the loaded word is runtime-guarded a FLAT INT list
                            // (`UB_TAG_FLAT` set, `UB_TAG_SLOT` clear), which is immutable and
                            // bump-pinned, so an OWNED push is aliasing-safe for the same reason
                            // MapList's is — release no-ops on FLAT and every append path
                            // copies out of it rather than into it.
                            Some(Kind::IntListList(_)) => kinds.push(Kind::IntList(Own::Owned)),
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed Index receiver kind {other:?}"
                                )))
                            }
                        },
                        Some(Kind::Str(_)) => {
                            match kinds.pop() {
                                Some(Kind::StrIntMap(_)) => {}
                                other => {
                                    return Err(JitError::Unsupported(format!(
                                        "unboxed Index receiver kind {other:?}"
                                    )))
                                }
                            }
                            kinds.push(Kind::Int);
                        }
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Index subscript kind {other:?}"
                            )))
                        }
                    }
                }
                Op::IterElems => {
                    // Lever-3 POINTER-WALK init (mirrors the emit arm exactly): an INT list at
                    // the desugar's `IterElems; Const(0)` site becomes (end, cursor) pointer
                    // cells — Len/Lt/Index/j+1 then strength-reduce per-op. The collect-walk's
                    // mutation guard proves the iterated slot is never written, so the list is
                    // a flat snapshot. Gate: the Const(0) is same-block (not a leader).
                    let ptr_walk = matches!(kinds.last(), Some(Kind::IntList(Own::Borrowed)))
                        && !is_leader.get(ip + 1).copied().unwrap_or(true)
                        && matches!(code.get(ip + 1), Some(Op::Const(c))
                        if matches!(
                            program.functions[func_idx].chunk.consts.get(*c),
                            Some(Value::Int(0))
                        ));
                    if ptr_walk {
                        kinds.pop();
                        kinds.push(Kind::IterEnd);
                        kinds.push(Kind::IterPtr);
                        ip += 1; // consume the Const(0) — the emit mirrors with skip_ip
                    } else {
                        // For-in lowering (B1): the iterable normalizes to its element list. A
                        // BORROWED flat-able Str list handle IS that snapshot (sealed lists
                        // are immutable within this subset) — identity. Owned/other iterables
                        // → VM fallback (fail closed).
                        match kinds.pop() {
                            Some(Kind::StrList(Own::Borrowed)) => {
                                kinds.push(Kind::StrList(Own::Borrowed))
                            }
                            Some(Kind::IntList(Own::Borrowed)) => {
                                kinds.push(Kind::IntList(Own::Borrowed))
                            }
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed IterElems operand kind {other:?}"
                                )))
                            }
                        }
                    }
                }
                Op::Len => {
                    // List length (the for-in inner-loop bound): BORROWED list → Int; an
                    // IterEnd bound re-pushes itself (the pointer IS the bound — lever 3).
                    match kinds.pop() {
                        Some(Kind::IterEnd) => kinds.push(Kind::IterEnd),
                        Some(Kind::StrList(Own::Borrowed)) | Some(Kind::IntList(Own::Borrowed)) => {
                            kinds.push(Kind::Int)
                        }
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Len operand kind {other:?}"
                            )))
                        }
                    }
                }
                Op::Concat(n) if *n >= 2 => {
                    // Mixed interpolation: `Str` operands concatenate; an `Int` operand renders
                    // to its decimal string first (`rt_u_int_to_str` — always inline-short).
                    // Anything else (floats/bools/handles) → VM fallback.
                    for _ in 0..*n {
                        match kinds.pop() {
                            Some(Kind::Str(_)) | Some(Kind::Int) => {}
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed Concat operand kind {other:?}"
                                )))
                            }
                        }
                    }
                    kinds.push(Kind::Str(Own::Owned));
                }
                Op::CallNative(id, 1) if unboxed_native_is_str_len(*id) => {
                    match kinds.pop() {
                        Some(Kind::Str(_)) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed String.length operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::CallNative(id, 1) if unboxed_native_is_list_len(*id) => {
                    // Any list kind, any ownership — mirrors `arm_list_len` exactly. An
                    // OWNED operand dies here (measure-then-free at emit — the
                    // `List.length(q.params())` shape: length of a fresh clone).
                    match kinds.pop() {
                        Some(Kind::IntList(_))
                        | Some(Kind::StrList(_))
                        | Some(Kind::DynList(_)) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed List.length operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::CallNative(id, 2)
                    if unboxed_native_is_list_append(*id)
                        && (matches!(kinds.last(), Some(Kind::Dyn))
                            || matches!(
                                kinds.get(kinds.len().wrapping_sub(2)),
                                Some(Kind::DynList(_))
                            )) =>
                {
                    // W7: a DYN element (tag-dispatched) or a DynList receiver — the boxed
                    // tag-aware clone-append helper; result = a fresh Owned DynList.
                    let elem = kinds.pop();
                    let lhs = kinds.pop();
                    let elem_ok = matches!(
                        elem,
                        Some(
                            Kind::Dyn
                                | Kind::Int
                                | Kind::Float
                                | Kind::Bool
                                | Kind::Str(Own::Owned)
                                | Kind::Str(Own::ConstBorrow)
                        )
                    );
                    let lhs_ok = matches!(
                        lhs,
                        Some(Kind::StrList(_) | Kind::IntList(_) | Kind::DynList(_))
                    );
                    if !elem_ok || !lhs_ok {
                        return Err(JitError::Unsupported(format!(
                            "unboxed dyn List.append operand kinds ({lhs:?}, {elem:?})"
                        )));
                    }
                    kinds.push(Kind::DynList(Own::Owned));
                }
                Op::CallNative(id, 2)
                    if unboxed_native_is_list_append(*id)
                        && accumulator_site(code, &depth_at, &is_leader, ip).is_some()
                        && matches!(kinds.last(), Some(Kind::Int))
                        && matches!(
                            kinds.get(kinds.len().wrapping_sub(2)),
                            Some(Kind::IntList(_))
                        ) =>
                {
                    // The listappend vertical: ONLY at a proven accumulator site (the lhs is
                    // the dying borrow of the slot the following SetLocal rewrites) AND the
                    // int-list shape — the emit consumes it into an ACL builder record. A
                    // non-int accumulator site (a str-list `out = append(out, q)` loop)
                    // falls THROUGH to the general clone arm below (guard order mirrors
                    // emit exactly).
                    match (kinds.pop(), kinds.pop()) {
                        (Some(Kind::Int), Some(Kind::IntList(_))) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed List.append operand kinds {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::IntList(Own::Owned));
                }
                Op::CallNative(id, 2)
                    if unboxed_native_is_list_append(*id)
                        && accumulator_site(code, &depth_at, &is_leader, ip).is_some()
                        && (matches!(
                            kinds.last(),
                            Some(Kind::Str(Own::Owned) | Kind::Str(Own::ConstBorrow))
                        ) || (matches!(kinds.last(), Some(Kind::Str(Own::Borrowed)))
                            && movable_dying_elem(&program.functions[func_idx], ip, &kinds)
                                .is_some()))
                        && matches!(
                            kinds.get(kinds.len().wrapping_sub(2)),
                            Some(Kind::StrList(_))
                        ) =>
                {
                    // L2a: the STR-list accumulator vertical (`out = List.append(out, q)` in
                    // the qualify loops) — the emit consumes the lhs into a STR-word ACL
                    // builder record (in-place word push, zero clones). The element word
                    // must be one the record can OWN: Owned moves in, a const word's later
                    // frees no-op; a BORROWED elem (would double-free with its owner) falls
                    // THROUGH to the general clone arm (guard order mirrors emit exactly).
                    let elem = kinds.pop();
                    let lhs = kinds.pop();
                    match (&elem, &lhs) {
                        (
                            Some(
                                Kind::Str(Own::Owned)
                                | Kind::Str(Own::ConstBorrow)
                                | Kind::Str(Own::Borrowed),
                            ),
                            Some(Kind::StrList(_)),
                        ) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed List.append operand kinds {other:?}"
                            )))
                        }
                    }
                    // A Borrowed elem is a DYING-LOCAL move (the guard proved it): the
                    // record consumes the word, so VOID the source slot — its later Pop
                    // pops Unknown (no release, no double free with the record).
                    if matches!(elem, Some(Kind::Str(Own::Borrowed))) {
                        let v = movable_dying_elem(&program.functions[func_idx], ip, &kinds)
                            .expect("guard proved movable elem");
                        if let Some(cell) = kinds.get_mut(v) {
                            *cell = Kind::Unknown;
                        }
                    }
                    kinds.push(Kind::StrList(Own::Owned));
                }
                Op::CallNative(id, 2) if unboxed_native_is_list_append(*id) => {
                    // The GENERAL (non-accumulator) `List.append` — full clone semantics via
                    // `rt_u_list_append_clone` (a fresh BOXED list; inputs untouched), exactly
                    // the VM native. Mirrors the emit arm (fail closed).
                    match (kinds.pop(), kinds.pop()) {
                        (Some(Kind::Int), Some(Kind::IntList(_))) => {
                            kinds.push(Kind::IntList(Own::Owned));
                        }
                        (Some(Kind::Str(_)), Some(Kind::StrList(_))) => {
                            kinds.push(Kind::StrList(Own::Owned));
                        }
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed List.append operand kinds {other:?}"
                            )))
                        }
                    }
                }
                Op::CallNative(id, 2)
                    if unboxed_native_is_list_max_by(*id) || unboxed_native_is_list_min_by(*id) =>
                {
                    // The ??-FUSED extreme fold: admission requires the full Coalesce window,
                    // then the six consumed desugar ops are skipped (the emit mirrors with its
                    // range skip; `leaders` suppressed the window's own jump).
                    admit_extreme_by(program, info, disc, &mut kinds, func_idx, ip)?;
                    ip += 6;
                }
                Op::CallNative(id, 2)
                    if unboxed_native_is_list_map(*id)
                        || unboxed_native_is_list_count(*id)
                        || unboxed_native_is_list_sum_by(*id)
                        || unboxed_native_is_list_filter(*id) =>
                {
                    admit_list_hof(program, info, disc, &mut kinds, *id)?;
                }
                Op::CallNative(id, 3) if unboxed_native_is_list_reduce(*id) => {
                    admit_list_reduce(program, info, disc, &mut kinds)?;
                }
                Op::CallNative(id, 1) if unboxed_native_is_map_keys(*id) => {
                    admit_map_query1(&mut kinds, Kind::StrList(Own::Owned), "Map.keys")?;
                }
                Op::CallNative(id, 1) if unboxed_native_is_map_values(*id) => {
                    admit_map_query1(&mut kinds, Kind::IntList(Own::Owned), "Map.values")?;
                }
                Op::CallNative(id, 1) if unboxed_native_is_map_size(*id) => {
                    admit_map_query1(&mut kinds, Kind::Int, "Map.size")?;
                }
                Op::CallNative(id, 2) if unboxed_native_is_map_merge(*id) => {
                    admit_map_merge(&mut kinds)?;
                }
                Op::CallNative(id, 2) if unboxed_native_is_map_map(*id) => {
                    admit_map_hof(program, info, disc, &mut kinds, false, "Map.map")?;
                }
                Op::CallNative(id, 2) if unboxed_native_is_map_filter(*id) => {
                    admit_map_hof(program, info, disc, &mut kinds, true, "Map.filter")?;
                }
                Op::CallNative(id, 2) if unboxed_native_set_op(*id).is_some() => {
                    admit_set_op(&mut kinds)?;
                }
                Op::CallNative(id, 1) if unboxed_native_is_set_size(*id) => {
                    admit_set_size(&mut kinds)?;
                }
                Op::CallNative(id, 2) if unboxed_native_is_str_contains(*id) => {
                    admit_str_predicate(&mut kinds, 2, "String.contains")?;
                }
                Op::CallNative(id, 1) if unboxed_native_trim_which(*id).is_some() => {
                    admit_trim(&mut kinds)?
                }
                Op::CallNative(id, 1) if unboxed_native_validate_which(*id).is_some() => {
                    admit_str_predicate(&mut kinds, 1, "Validation")?;
                }
                Op::CallNative(id, 2) if unboxed_native_is_map_has(*id) => {
                    if !admit_const_read(&mut kinds, true) {
                        admit_map_has(&mut kinds)?;
                    }
                }
                Op::CallNative(id, 1) if unboxed_native_is_set_of(*id) => {
                    // The setcontains vertical (Set.of) takes a FRESH OWNED int list and frees it.
                    // Owned-ONLY is the double-free gate (a Borrowed copy aliases its source local).
                    match kinds.pop() {
                        Some(Kind::IntList(Own::Owned)) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Set.of operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::IntSet(Own::Owned));
                }
                Op::CallNative(id, 2) if unboxed_native_is_set_contains(*id) => {
                    // The setcontains vertical: an `Int` needle over an `IntSet` → `Bool` (member?).
                    // The set is a QUERY — NOT consumed (mirrors Map.has); the needle is a scalar.
                    // A miss is a clean `false`, never a fault.
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Set.contains needle kind {other:?}"
                            )))
                        }
                    }
                    match kinds.pop() {
                        Some(Kind::IntSet(_)) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Set.contains receiver kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Bool);
                }
                Op::CallNative(id, 2) if unboxed_native_is_list_contains(*id) => {
                    // The listcontains vertical: an `Int` needle over an `IntList` → `Bool` (member?).
                    // The list is a QUERY — NOT consumed (mirrors Set.contains); a miss is a clean
                    // `false`, never a fault. Any Own is fine (the emit frees nothing); a
                    // list that is not flat goes to a helper (`emit_unboxed/list_contains.rs`).
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed List.contains needle kind {other:?}"
                            )))
                        }
                    }
                    match kinds.pop() {
                        Some(Kind::IntList(_)) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed List.contains receiver kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Bool);
                }
                Op::CallNative(id, 2) if unboxed_native_is_bridge2(*id) => {
                    // The generic pure-native bridge (join/contains/splitOnce/drop) — the
                    // helper calls the registered native itself; kinds from the shape table.
                    let b2 = kinds.pop();
                    let a2 = kinds.pop();
                    match (a2, b2) {
                        (Some(ka), Some(kb)) => match unboxed_native_bridge2(*id, &ka, &kb) {
                            Some((_, out)) => kinds.push(out),
                            None => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed bridge2 native operand kinds ({ka:?}, {kb:?})"
                                )))
                            }
                        },
                        other => {
                            return Err(JitError::Codegen(format!(
                                "unboxed analyze: bridge2 underflow {other:?}"
                            )))
                        }
                    }
                }
                Op::CallNative(id, 1) if unboxed_native_is_to_string(*id) => {
                    // `Conversion.toString(int)` — the interpolation renderer's exact bytes.
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed toString operand kind {other:?} (deferred)"
                            )))
                        }
                    }
                    kinds.push(Kind::Str(Own::Owned));
                }
                Op::CallNative(id, 1) if unboxed_native_is_to_float(*id) => {
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed toFloat operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Float);
                }
                Op::CallNative(id, 1) if unboxed_native_is_truncate(*id) => {
                    match kinds.pop() {
                        Some(Kind::Float) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed truncate operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::CallNative(id, 2) if unboxed_native_is_math_max(*id) => {
                    // `Math.max(int, int): int` — pure scalar signed max. Both operands must be
                    // `Int` (the second is on top, popped first); the result is `Int`.
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Math.max operand kind {other:?}"
                            )))
                        }
                    }
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Math.max operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::CallNative(id, 2) if unboxed_native_is_math_min(*id) => {
                    // `Math.min(int, int): int` — pure scalar signed min. Both operands must be
                    // `Int` (the second is on top, popped first); the result is `Int`.
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Math.min operand kind {other:?}"
                            )))
                        }
                    }
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Math.min operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::CallNative(id, 1) if unboxed_native_is_math_sign(*id) => {
                    // `Math.sign(int): int` — pure scalar sign (-1/0/1). Operand must be `Int`;
                    // result is `Int`.
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Math.sign operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::CallNative(id, 1) if unboxed_native_is_math_abs(*id) => {
                    // `Math.abs(int): int` — pure scalar absolute value with an `i64::MIN` fault
                    // guard. Operand must be `Int`; result is `Int`.
                    match kinds.pop() {
                        Some(Kind::Int) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed Math.abs operand kind {other:?}"
                            )))
                        }
                    }
                    kinds.push(Kind::Int);
                }
                Op::Pop => {
                    // W7: a discarded Dyn would need a tag-gated payload release — no
                    // consumer produces the shape yet (union params are read, not discarded).
                    if matches!(kinds.last(), Some(Kind::Dyn)) {
                        return Err(JitError::Unsupported(
                            "unboxed: Pop of a union (Dyn) value (deferred)".to_string(),
                        ));
                    }
                    kinds.pop();
                }
                Op::AddI
                    if matches!(kinds.get(kinds.len().wrapping_sub(2)), Some(Kind::IterPtr)) =>
                {
                    // Lever 3: the desugar's `j + 1` (always `Const(1); AddI`) strength-reduces
                    // to `cursor + step` (`int_walk.rs`) — mirror the emit gate exactly.
                    if !(ip >= 1
                        && matches!(code.get(ip - 1), Some(Op::Const(c))
                        if matches!(
                            program.functions[func_idx].chunk.consts.get(*c),
                            Some(Value::Int(1))
                        )))
                    {
                        return Err(JitError::Unsupported(
                            "unboxed: non-unit increment on an iter cursor".to_string(),
                        ));
                    }
                    kinds.pop();
                    kinds.pop();
                    kinds.push(Kind::IterPtr);
                }
                Op::AddI
                | Op::SubI
                | Op::MulI
                | Op::DivI
                | Op::RemI
                | Op::BitAnd
                | Op::BitOr
                | Op::BitXor
                | Op::Shl
                | Op::Shr => {
                    let (b2, a2) = (kinds.pop(), kinds.pop());
                    if matches!(b2, Some(Kind::IterPtr | Kind::IterEnd))
                        || matches!(a2, Some(Kind::IterPtr | Kind::IterEnd))
                    {
                        return Err(JitError::Unsupported(
                            "unboxed: arithmetic on iter pointers (desugar drift)".to_string(),
                        ));
                    }
                    kinds.push(Kind::Int);
                }
                // Both operands must be proven `Float`: an `Unknown` one is an I64 value, and the emit's
                // `fmul` on it made an I64 result stored into an F64 variable (a Cranelift panic,
                // JIT-FLOAT-ARITH-UNKNOWN-OPERAND, found by the generated differential 2026-12-09).
                Op::AddF | Op::SubF | Op::MulF | Op::DivF => {
                    let (b_k, a_k) = (kinds.pop(), kinds.pop());
                    if a_k != Some(Kind::Float) || b_k != Some(Kind::Float) {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: float arithmetic on ({a_k:?}, {b_k:?}) operands"
                        )));
                    }
                    kinds.push(Kind::Float);
                }
                // Int or float negation, by the operand's kind; an operand of any other kind is not
                // provably numeric here, so the function declines (JIT-NEG-FLOAT-AS-INT).
                Op::Neg => match kinds.pop() {
                    Some(k @ (Kind::Int | Kind::Float)) => kinds.push(k),
                    other => {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: `Neg` on a {other:?} operand"
                        )))
                    }
                },
                Op::Not => {
                    kinds.pop();
                    kinds.push(Kind::Bool);
                }
                // An int only, unlike `Neg`.
                Op::BitNot => {
                    kinds.pop();
                    kinds.push(Kind::Int);
                }
                Op::Lt
                    if matches!(kinds.last(), Some(Kind::IterEnd))
                        && matches!(
                            kinds.get(kinds.len().wrapping_sub(2)),
                            Some(Kind::IterPtr)
                        ) =>
                {
                    // Lever 3: the desugar's `j < Len(elems)` header — one unsigned compare.
                    kinds.pop();
                    kinds.pop();
                    kinds.push(Kind::Bool);
                }
                op @ (Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge) => {
                    if let Some(known) = null_test(&kinds, op) {
                        known?;
                    }
                    let (b2, a2) = (kinds.pop(), kinds.pop());
                    if matches!(b2, Some(Kind::IterPtr | Kind::IterEnd))
                        || matches!(a2, Some(Kind::IterPtr | Kind::IterEnd))
                    {
                        return Err(JitError::Unsupported(
                            "unboxed: comparison on iter pointers (desugar drift)".to_string(),
                        ));
                    }
                    kinds.push(Kind::Bool);
                }
                Op::GetLocal(slot) => {
                    let k = *kinds.get(*slot).ok_or_else(|| {
                        JitError::Codegen(format!(
                            "unboxed analyze: GetLocal slot {slot} underflow"
                        ))
                    })?;
                    // Single-use param MOVE: the unique read of an Owned-str param transfers
                    // the word's ownership to the stack and kills the slot (`Unknown`) — the
                    // ctor-argument flow. Everything else is a BORROW: the slot keeps
                    // ownership; the copy is never freed by its consumer.
                    // W7: a Dyn cell is MOVE-ONLY — `borrowed_copy(Dyn)` would alias the
                    // owned str payload (two cells, one word, consumer releases → double
                    // free), and no borrowed-Dyn kind exists to mark the copy inert.
                    let movable = matches!(
                        k,
                        Kind::Str(Own::Owned)
                            | Kind::StrList(Own::Owned)
                            | Kind::IntList(Own::Owned)
                            | Kind::StrIntMap(Own::Owned)
                            | Kind::DynList(Own::Owned)
                            | Kind::Dyn
                    );
                    if *slot < single_use.len() && single_use[*slot] && movable {
                        kinds[*slot] = Kind::Unknown;
                        kinds.push(k);
                    } else if k == Kind::Dyn {
                        return Err(JitError::Unsupported(
                            "unboxed: multi-use union (Dyn) param (deferred)".to_string(),
                        ));
                    } else if matches!(k, Kind::IntSet(_) | Kind::SetList(_)) {
                        kinds.push(set_copy(k, query_copy(program, code, &is_leader, ip)));
                    } else {
                        kinds.push(borrowed_copy(k));
                    }
                }
                Op::SetLocal(slot) => {
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: SetLocal underflow".to_string())
                    })?;
                    if *slot >= kinds.len() {
                        return Err(JitError::Codegen(format!(
                            "unboxed analyze: SetLocal slot {slot} past top {}",
                            kinds.len()
                        )));
                    }
                    // Handle writes (the accumulator pattern `s = s + x` / the reset `s = ""`):
                    // the OLD value is freed at emit (runtime-bit-gated release ladder), the slot
                    // takes the incoming kind. Storing a `Borrowed` handle is DENIED (the slot's
                    // later free would recycle the original), and so is a write while another cell
                    // borrows the old value (`Borrows`). Kind-changing writes are fine.
                    if matches!(
                        k,
                        Kind::Str(Own::Borrowed)
                            | Kind::StrList(Own::Borrowed)
                            | Kind::StrIntMap(Own::Borrowed)
                            | Kind::IntList(Own::Borrowed)
                            | Kind::IntListList(Own::Borrowed)
                            | Kind::IntSet(Own::Borrowed)
                            | Kind::SetList(Own::Borrowed)
                            | Kind::DynList(Own::Borrowed)
                            | Kind::Inst(_, Own::Borrowed)
                    ) {
                        return Err(JitError::Unsupported(
                            "unboxed: SetLocal of a borrowed handle (aliasing — deferred)"
                                .to_string(),
                        ));
                    }
                    // W7: storing a Dyn needs the pair-copy — no consumer needs it yet (union
                    // params are read once). Overwriting one frees it by its tag.
                    if k == Kind::Dyn {
                        return Err(JitError::Unsupported(
                            "unboxed: SetLocal of a union (Dyn) value (deferred)".to_string(),
                        ));
                    }
                    let by = ip.saturating_sub(1);
                    let in_place = accumulator_site(code, &depth_at, &is_leader, by).is_some()
                        || accumulator_chain(code, &depth_at, &is_leader, by).is_some();
                    borrows.slot_set(*slot, &kinds, in_place);
                    kinds[*slot] = k;
                }
                Op::SetIndexLocal(slot) => {
                    // The mapinsert vertical (`m[k] = v`) — mirrors `arm_set_index_map_local`
                    // exactly (fail closed): an Int value over a borrowed/const string key, on
                    // an OWNED map slot no other cell borrows (`Borrows`), so the in-place write
                    // matches the VM's `Rc::make_mut` refcount-1 COW path byte-for-byte.
                    match (kinds.pop(), kinds.pop()) {
                        (Some(Kind::Int), Some(Kind::Str(_))) => {}
                        other => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed SetIndexLocal operand kinds {other:?}"
                            )))
                        }
                    }
                    if !matches!(kinds.get(*slot), Some(Kind::StrIntMap(Own::Owned))) {
                        return Err(JitError::Unsupported(format!(
                            "unboxed SetIndexLocal map slot kind {:?}",
                            kinds.get(*slot)
                        )));
                    }
                    borrows.slot_ends(*slot, &kinds);
                }
                // Enum vertical: MakeEnum pops the payload(s), pushes the two-word register enum;
                // MatchTag pops the scrutinee copy, pushes the tag-compare bool; GetEnumField(0)
                // pops the enum, pushes its payload. Only ≤1-int-payload variants are in the
                // subset (mirrors `collect_functions_unboxed`); anything else → VM fallback.
                Op::MakeEnum(idx) => {
                    let arity = program.enum_descs[*idx].arity;
                    if arity > 1 {
                        return Err(JitError::Unsupported(
                            "unboxed: MakeEnum arity > 1 (deferred)".to_string(),
                        ));
                    }
                    for _ in 0..arity {
                        let k = kinds.pop().ok_or_else(|| {
                            JitError::Codegen("unboxed analyze: MakeEnum underflow".to_string())
                        })?;
                        if k != Kind::Int {
                            return Err(JitError::Unsupported(format!(
                                "unboxed: MakeEnum payload kind {k:?} (deferred)"
                            )));
                        }
                    }
                    kinds.push(Kind::EnumInt);
                }
                // `MatchTagName` rides the same register shape; its name-uniqueness gate lives in
                // `collect_functions_unboxed` (single-desc names make tag-compare ≡ name-compare).
                Op::MatchTag(_) | Op::MatchTagName(_) => {
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: MatchTag underflow".to_string())
                    })?;
                    if k != Kind::EnumInt {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: MatchTag operand kind {k:?} (deferred)"
                        )));
                    }
                    kinds.push(Kind::Bool);
                }
                Op::GetEnumField(i) => {
                    if *i != 0 {
                        return Err(JitError::Unsupported(
                            "unboxed: GetEnumField index > 0 (deferred)".to_string(),
                        ));
                    }
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: GetEnumField underflow".to_string())
                    })?;
                    if k != Kind::EnumInt {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: GetEnumField operand kind {k:?} (deferred)"
                        )));
                    }
                    kinds.push(Kind::Int);
                }
                // A fixed runtime fault (match-exhaustiveness backstop) — a TERMINATOR: no
                // fall-through successor, no propagated edge (mirrors `reachable`).
                Op::Fault(_) => {
                    break;
                }
                // Native try/catch: `PushHandler(t)` establishes the HANDLER EDGE — the pad
                // `t` is entered (by a throw anywhere in the range) with the cells below this
                // height plus the thrown value on top (the VM's unwind truncates to this
                // height and pushes the payload). A cell below may hold another kind by the
                // time of the throw: every op that can throw is an edge of its own, below. The thrown value's class is the
                // graph-wide singleton (not yet known -> held, the fixpoint retries once a
                // `Throw` is discovered). Fall-through continues into the try body unchanged.
                Op::PushHandler(t) => {
                    pad_height[*t] = kinds.len();
                    match info.thrown_class {
                        Some(c) => {
                            let entry = catch_entry(&kinds, kinds.len(), c);
                            propagate(
                                &mut borrows,
                                &mut leader_state,
                                &mut work,
                                *t,
                                &entry,
                                kinds.len(),
                            )?;
                        }
                        // Not yet known — DEFER (don't fail here): keep walking the try
                        // body so its call sigs / method discoveries land THIS round. The
                        // only `Throw` sites may live in methods that exact walk discovers
                        // (the sqlbuild shape: `qualify` throws, reached only through the
                        // builder chain inside the try) — failing at the marker would
                        // deadlock the fixpoint. The held error at the walk's end keeps
                        // this function declined until the class is known; the pad block
                        // simply stays unreached this round.
                        None => pad_deferred = true,
                    }
                }
                Op::PopHandler => {}
                // `Throw` pops the payload (an owned instance) and transfers control — a
                // TERMINATOR (the emit arm unwinds to the active pad or returns code 6).
                Op::Throw => {
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: Throw underflow".to_string())
                    })?;
                    let Kind::Inst(c, _) = k else {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: Throw of {k:?} (deferred)"
                        )));
                    };
                    disc.throw_classes.push(c);
                    let below = handler_at[ip].map_or(0, |pad_ip| pad_height[pad_ip]);
                    thrown_local(code, &is_leader, ip, &kinds, below, k)?;
                    if let (Some(pad_ip), Some(c)) = (handler_at[ip], info.thrown_class) {
                        let entry = catch_entry(&kinds, below, c);
                        propagate(
                            &mut borrows,
                            &mut leader_state,
                            &mut work,
                            pad_ip,
                            &entry,
                            below,
                        )?;
                    }
                    break;
                }
                // `value instanceof Name` on a STATICALLY-classed instance folds to a
                // constant (class name match or supertype membership — the same
                // `class_implements` oracle the VM consults).
                Op::IsInstance(_) => {
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: IsInstance underflow".to_string())
                    })?;
                    if !matches!(k, Kind::Inst(..)) {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: IsInstance on {k:?} (deferred)"
                        )));
                    }
                    kinds.push(Kind::Bool);
                }
                // Closure vertical: a capture-free `MakeClosure` is a STATIC target — the kind
                // carries the function index; `CallValue` on it is a direct call (models the
                // return `Int`, like `Call`). Captures / non-`Fn` callees / a static arity
                // mismatch (the VM renders that fault) → VM fallback.
                Op::MakeClosure(f) => match program.functions[*f].n_captures {
                    0 => kinds.push(Kind::Fn(*f)),
                    1 => {
                        // hofpipe: ONE int capture — the popped capture word stays in its
                        // cell, which becomes the FnCap1 value (same depth, zero moves).
                        match kinds.pop() {
                            Some(Kind::Int) => {}
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed: non-int closure capture {other:?} (deferred)"
                                )))
                            }
                        }
                        kinds.push(Kind::FnCap1(*f));
                    }
                    _ => {
                        return Err(JitError::Unsupported(
                            "unboxed: closure with 2+ captures (deferred)".to_string(),
                        ))
                    }
                },
                Op::CallValue(argc) => {
                    let sig = kinds.split_off(kinds.len().saturating_sub(*argc));
                    if sig.iter().any(|k| {
                        k.is_handle() || *k == Kind::EnumInt || matches!(k, Kind::Fn(_) | Kind::Dyn)
                    }) {
                        return Err(JitError::Unsupported(
                            "unboxed: handle/enum/fn argument to CallValue (deferred)".to_string(),
                        ));
                    }
                    let callee = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: CallValue underflow".to_string())
                    })?;
                    let Kind::Fn(f) = callee else {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: CallValue on {callee:?} (deferred)"
                        )));
                    };
                    // Capture-free ⇒ n_params == arity; a mismatch is the VM's canonical
                    // "wrong number of arguments" fault — fall back so it renders there.
                    if program.functions[f].arity != *argc {
                        return Err(JitError::Unsupported(
                            "unboxed: CallValue arity mismatch (VM renders the fault)".to_string(),
                        ));
                    }
                    if info.this_inst.get(f).copied().flatten().is_some() {
                        return Err(JitError::Unsupported(
                            "unboxed: CallValue to a method body (deferred)".to_string(),
                        ));
                    }
                    disc.call(info, f, sig);
                    kinds.push(info.ret_of(f));
                }
                Op::Call(callee) => {
                    if info.this_inst.get(*callee).copied().flatten().is_some() {
                        // A method body's slot 0 is an injected instance — a plain `Call` would
                        // pass an untyped int there. Only `CallMethod` may reach it.
                        return Err(JitError::Unsupported(
                            "unboxed: plain Call to a method body (deferred)".to_string(),
                        ));
                    }
                    let arity = program.functions[*callee].arity;
                    let mut sig: Vec<Kind> = Vec::with_capacity(arity);
                    for slot in (0..arity).rev() {
                        let k = kinds.pop().ok_or_else(|| {
                            JitError::Codegen("unboxed analyze: Call underflow".to_string())
                        })?;
                        match k {
                            // A string/list argument MOVES into the callee (its param is a
                            // single-use-moved Owned slot there; a const word's later frees
                            // no-op). A BORROWED word CLONES at the emit boundary (W9 — PHP
                            // value semantics: `this.field` forwarded into the next builder;
                            // passing the raw word would leave the owner and the callee both
                            // freeing it), so every str/list ownership is accepted here and
                            // the callee always receives an Owned word.
                            Kind::Str(_) => {
                                sig.push(Kind::Str(Own::Owned));
                            }
                            Kind::StrList(_) => {
                                sig.push(Kind::StrList(Own::Owned));
                            }
                            Kind::IntList(_) => {
                                sig.push(Kind::IntList(Own::Owned));
                            }
                            // No map clone repr: a borrowed one is lent, or denied by the handle
                            // guard below.
                            Kind::StrIntMap(own)
                                if own == Own::Owned || info.is_lent(*callee, slot) =>
                            {
                                sig.push(Kind::StrIntMap(Own::Owned));
                            }
                            Kind::DynList(_) => {
                                sig.push(Kind::DynList(Own::Owned));
                            }
                            // A function argument crosses as its compile-time IDENTITY, so that
                            // `param_over` carries it into the callee — see [`Kind::Fn`] (DEC-444).
                            Kind::Fn(f) => sig.push(Kind::Fn(f)),
                            k if blocked_as_call_arg(&k) => {
                                return Err(JitError::Unsupported(
                                    "unboxed: handle/enum argument to Call (deferred)".to_string(),
                                ));
                            }
                            other => sig.push(other),
                        }
                    }
                    // Record EVERY call sig (not just handle-arg ones): the usage pre-pass no
                    // longer stamps ctor/method-arg params, so int-only callees need their
                    // param proofs from here too (the un-recorded gap silently declined the
                    // whole objalloc/methodcall graphs — a 60-85x regression the ratchet
                    // caught).
                    sig.reverse(); // popped last-arg-first; record declaration order
                    disc.call(info, *callee, sig);
                    kinds.push(info.ret_of(*callee));
                }
                // Object vertical: flat arena instances + static field offsets + statically-
                // dispatched methods. Gates: every field a parameter or a constant (`inst_fields.rs`),
                // at most 15 fields, non-overloaded methods.
                Op::MakeInstance(cidx) => {
                    let desc = &program.class_descs[*cidx];
                    let nf = desc.fields.len();
                    // ≤ 15 fields: 0..6 in slot A, A[7] = the B-slot index, 7..14 in B
                    // (the two-slot layout — SelectQuery's 11 fields drove the widening).
                    let this = kinds.len().checked_sub(nf).ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: MakeInstance underflow".to_string())
                    })?;
                    let others = constant_fields(
                        program,
                        &program.functions[func_idx],
                        &is_leader,
                        (ip, this),
                        desc,
                    )?;
                    // Fields are Int words or Str handle words the instance takes OWNERSHIP of
                    // (a Borrowed str operand would alias a live local - its later field-free
                    // double-frees - DENY; ConstBorrow words are runtime-bit-clear, safe).
                    // Record the ownership-normalized signature for the fixpoint's per-class
                    // field-kind table (drives GetField/SetField typing + kinded release).
                    let mut sig: Vec<Kind> = Vec::with_capacity(nf);
                    for _ in 0..nf {
                        let k = kinds.pop().ok_or_else(|| {
                            JitError::Codegen("unboxed analyze: MakeInstance underflow".to_string())
                        })?;
                        match k {
                            Kind::Int => sig.push(Kind::Int),
                            Kind::Str(Own::Owned) | Kind::Str(Own::ConstBorrow) => {
                                sig.push(Kind::Str(Own::Owned))
                            }
                            // W-slice: handle-list/map fields — the field takes the word
                            // (ownership moves in; a Borrowed arg would alias — DENY).
                            Kind::StrList(Own::Owned) => sig.push(Kind::StrList(Own::Owned)),
                            Kind::IntList(Own::Owned) => sig.push(Kind::IntList(Own::Owned)),
                            Kind::StrIntMap(Own::Owned) => sig.push(Kind::StrIntMap(Own::Owned)),
                            Kind::DynList(Own::Owned) => sig.push(Kind::DynList(Own::Owned)),
                            other => {
                                return Err(JitError::Unsupported(format!(
                                    "unboxed: MakeInstance {} field {} kind {other:?} (deferred)",
                                    program.class_descs[*cidx].class,
                                    // popped top-first ⇒ this is ctor-push position nf-1-len
                                    nf - 1 - sig.len(),
                                )));
                            }
                        }
                    }
                    // Operands popped top-first = REVERSE ctor push order; store push order.
                    sig.reverse();
                    sig.extend(others);
                    disc.inst_fields.push((*cidx, sig));
                    kinds.push(Kind::Inst(*cidx, Own::Owned));
                }
                Op::CloneInstance => analyze_clone_instance(program, info, &mut kinds)?,
                Op::GetField(nidx) => {
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: GetField underflow".to_string())
                    })?;
                    let Kind::Inst(c, _) = k else {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: GetField on {k:?} (deferred)"
                        )));
                    };
                    let desc = &program.class_descs[c];
                    if desc.layout.slot(&program.names[*nidx]).is_none() {
                        return Err(JitError::Unsupported(
                            "unboxed: GetField name not in layout (VM renders the fault)"
                                .to_string(),
                        ));
                    }
                    // The field's kind comes from the fixpoint's per-class table (numbered
                    // by `inst_field`). Not yet recorded -> held-Unsupported, the
                    // fixpoint retries next round. A Str field read is a BORROW: the instance
                    // keeps ownership of the handle word.
                    let j = inst_field(desc, &program.names[*nidx]).ok_or_else(|| {
                        JitError::Unsupported(
                            "unboxed: GetField name not a ctor field (deferred)".to_string(),
                        )
                    })?;
                    // A handle read from a BORROWED receiver borrows (the instance keeps
                    // the word); from an OWNED receiver (a dying temp — `new C(..).f`) the
                    // result TAKES the field's word (`field_read_kind`). L2b: a proven
                    // single-read `this.field` in an owned-`this` method ALSO takes (the
                    // emit poisons the husk slot; the teardown release no-ops on it).
                    let take_from_husk = ip > 0
                        && matches!(code[ip - 1], Op::GetLocal(0))
                        && !is_leader[ip]
                        && matches!(k, Kind::Inst(_, Own::Borrowed))
                        && this_taken
                            .as_ref()
                            .is_some_and(|m| m.get(j).copied().flatten() == Some(ip));
                    match info.field_kind(c, j) {
                        Some(fk) => {
                            match field_read_kind(
                                fk,
                                matches!(k, Kind::Inst(_, Own::Owned)) || take_from_husk,
                            ) {
                                Some(out) => {
                                    field = Some((c, j));
                                    if take_from_husk {
                                        borrows.field_ends(c, j, &kinds);
                                    }
                                    kinds.push(out)
                                }
                                None => {
                                    return Err(JitError::Unsupported(format!(
                                        "unboxed: GetField field kind {fk:?} (deferred)"
                                    )));
                                }
                            }
                        }
                        None => {
                            return Err(JitError::Unsupported(
                                "unboxed: GetField before class signature is known (fixpoint retry)"
                                    .to_string(),
                            ));
                        }
                    }
                }
                Op::SetField(nidx) => {
                    let v = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: SetField underflow".to_string())
                    })?;
                    let k = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: SetField underflow".to_string())
                    })?;
                    let Kind::Inst(c, _) = k else {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: SetField on {k:?} (deferred)"
                        )));
                    };
                    let desc = &program.class_descs[c];
                    if desc.layout.slot(&program.names[*nidx]).is_none() {
                        return Err(JitError::Unsupported(
                            "unboxed: SetField name not in layout (VM no-op parity)".to_string(),
                        ));
                    }
                    let j = inst_field(desc, &program.names[*nidx]).ok_or_else(|| {
                        JitError::Unsupported(
                            "unboxed: SetField name not a ctor field (deferred)".to_string(),
                        )
                    })?;
                    // The stored value must MATCH the class's field kind; a Str store takes
                    // ownership of the word (Borrowed would alias a live local - DENY).
                    match (info.field_kind(c, j), v) {
                        (Some(Kind::Int), Kind::Int) => {}
                        (
                            Some(Kind::Str(_)),
                            Kind::Str(Own::Owned) | Kind::Str(Own::ConstBorrow),
                        ) => {}
                        (Some(Kind::StrList(_)), Kind::StrList(Own::Owned)) => {}
                        (Some(Kind::IntList(_)), Kind::IntList(Own::Owned)) => {}
                        (Some(Kind::StrIntMap(_)), Kind::StrIntMap(Own::Owned)) => {}
                        (Some(Kind::DynList(_)), Kind::DynList(Own::Owned)) => {}
                        (None, _) => {
                            return Err(JitError::Unsupported(
                                "unboxed: SetField before class signature is known (fixpoint retry)"
                                    .to_string(),
                            ));
                        }
                        (Some(fk), vv) => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed: SetField value kind {vv:?} into {fk:?} field (deferred)"
                            )));
                        }
                    }
                    borrows.field_ends(c, j, &kinds);
                }
                Op::CallMethod(nidx, argc) => {
                    // Args mirror the free-`Call` contract: scalars pass by word; a
                    // string/list/map argument MOVES (Owned into the callee's param slot);
                    // borrowed handles / enums / fns stay denied. The moved kinds are
                    // recorded as the method's param sig (slot 0 = `this`, injected by
                    // `this_inst` — Unknown here so the override leaves it alone).
                    let mut sig: Vec<Kind> = Vec::with_capacity(*argc + 1);
                    // The slots a borrowed map goes to, which must be lent.
                    let mut lent_maps: Vec<usize> = Vec::new();
                    for slot in (1..=*argc).rev() {
                        let k = kinds.pop().ok_or_else(|| {
                            JitError::Codegen("unboxed analyze: CallMethod underflow".to_string())
                        })?;
                        match k {
                            // W9: a BORROWED str/list arg clones at the emit boundary (PHP
                            // value semantics) — the callee always receives an Owned word.
                            Kind::Str(_) => {
                                sig.push(Kind::Str(Own::Owned));
                            }
                            Kind::StrList(_) => {
                                sig.push(Kind::StrList(Own::Owned));
                            }
                            Kind::IntList(_) => {
                                sig.push(Kind::IntList(Own::Owned));
                            }
                            // No map clone repr: a borrowed one is lent.
                            Kind::StrIntMap(own) => {
                                if own != Own::Owned {
                                    lent_maps.push(slot);
                                }
                                sig.push(Kind::StrIntMap(Own::Owned));
                            }
                            Kind::DynList(_) => {
                                sig.push(Kind::DynList(Own::Owned));
                            }
                            Kind::Fn(f) => sig.push(Kind::Fn(f)),
                            k if blocked_as_call_arg(&k) => {
                                return Err(JitError::Unsupported(
                                    "unboxed: handle/enum/fn argument to CallMethod (deferred)"
                                        .to_string(),
                                ));
                            }
                            other => sig.push(other),
                        }
                    }
                    let recv = kinds.pop().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: CallMethod underflow".to_string())
                    })?;
                    let Kind::Inst(c, _) = recv else {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: CallMethod on {recv:?} (deferred)"
                        )));
                    };
                    let key = (
                        program.class_descs[c].class.to_string(),
                        program.names[*nidx].clone(),
                    );
                    if program.method_overloads.contains_key(&key) {
                        return Err(JitError::Unsupported(
                            "unboxed: overloaded method (deferred)".to_string(),
                        ));
                    }
                    let Some(&target) = program.methods.get(&key) else {
                        return Err(JitError::Unsupported(
                            "unboxed: unresolved method (VM renders the fault)".to_string(),
                        ));
                    };
                    // Receiver becomes the callee's slot 0 (`this`), args at 1..=argc.
                    if program.functions[target].arity != *argc + 1 {
                        return Err(JitError::Unsupported(
                            "unboxed: CallMethod arity mismatch (VM renders the fault)".to_string(),
                        ));
                    }
                    disc.method_calls.push((target, c));
                    if lent_maps.iter().any(|s| !info.is_lent(target, *s)) {
                        return Err(JitError::Unsupported(
                            "unboxed: a borrowed map to a method that keeps it (deferred)"
                                .to_string(),
                        ));
                    }
                    // Record EVERY method sig (see the Call arm note — int-only methods need
                    // their param proofs from call sites now). Slot 0 carries the RECEIVER'S
                    // ownership (L2b): an Owned dying receiver at every site lets the callee
                    // compile with `this` OWNED (the site transfers the word, the method's
                    // teardown releases the husk); one borrowed site meets the whole method
                    // back to the borrowed compile (join_unknown_bottom's Inst arm).
                    let recv_own = match recv {
                        Kind::Inst(_, Own::Owned) => Own::Owned,
                        _ => Own::Borrowed,
                    };
                    sig.push(Kind::Inst(c, recv_own)); // slot 0 = `this`
                    sig.reverse(); // popped last-arg-first; record declaration order
                    disc.call(info, target, sig);
                    kinds.push(info.ret_of(target));
                }
                Op::Jump(t) => {
                    propagate(
                        &mut borrows,
                        &mut leader_state,
                        &mut work,
                        *t,
                        &kinds,
                        kinds.len(),
                    )?;
                    break;
                }
                Op::JumpIfFalse(t) => {
                    kinds.pop(); // the bool condition
                    propagate(
                        &mut borrows,
                        &mut leader_state,
                        &mut work,
                        *t,
                        &kinds,
                        kinds.len(),
                    )?;
                    propagate(
                        &mut borrows,
                        &mut leader_state,
                        &mut work,
                        ip + 1,
                        &kinds,
                        kinds.len(),
                    )?;
                    break;
                }
                Op::Return => {
                    let rk = *kinds.last().ok_or_else(|| {
                        JitError::Codegen("unboxed analyze: Return underflow".to_string())
                    })?;
                    let rk = match rk {
                        // OWNERSHIP-TRANSFER gate for an instance return (the synthesized-ctor
                        // shape): the escaping handle must be the function's OWN fresh
                        // allocation, and nothing else owned may be live (no leak at return —
                        // frame teardown emits no frees).
                        Kind::Inst(c, own) => {
                            // (a) no INSTANCE params — applies to the BORROWED-return lineage
                            //     only: a returned Inst borrow could alias a caller-owned
                            //     instance (double-free on the caller side). An OWNED Inst
                            //     provably comes from THIS function's own MakeInstance
                            //     (GetLocal copies are Borrowed and there is no Inst param
                            //     move), so instance params cannot be its lineage — the
                            //     builder-method shape (`this` in, fresh instance out).
                            if matches!(own, Own::Borrowed)
                                && param_kinds.iter().any(|k| matches!(k, Kind::Inst(..)))
                            {
                                return Err(JitError::Unsupported(
                                    "unboxed: borrowed instance return from a function with instance params (deferred)"
                                        .to_string(),
                                ));
                            }
                            // (b) owned-cell census below the returned top.
                            let below = &kinds[..kinds.len() - 1];
                            let owned: Vec<Kind> = below
                                .iter()
                                .copied()
                                .filter(|k| k.is_owned_handle())
                                .collect();
                            let transfer_ok = match own {
                                // Returned owned directly: any other owned cells are frame
                                // temps the emit's Return teardown now releases (W9) — an
                                // Owned Inst on the stack is unique (moves; GetLocal copies
                                // are Borrowed), so no below cell can back it.
                                Own::Owned => true,
                                // Returned a borrow of a local: exactly ONE owned cell — an
                                // instance of the SAME class (the borrowed lineage) — remains
                                // and TRANSFERS (the emit teardown releases only unions on
                                // this path, so the census must stay exact).
                                Own::Borrowed => {
                                    owned.len() == 1
                                        && matches!(owned[0], Kind::Inst(c2, Own::Owned) if c2 == c)
                                }
                                // Instances are never const-borrows (no instance consts exist);
                                // unreachable by construction — reject defensively.
                                Own::ConstBorrow => false,
                            };
                            if !transfer_ok {
                                return Err(JitError::Unsupported(
                                    "unboxed: instance return with ambiguous ownership (deferred)"
                                        .to_string(),
                                ));
                            }
                            // The caller receives ownership.
                            Kind::Inst(c, Own::Owned)
                        }
                        // A str/list return always reaches the caller as a fresh/transferred
                        // OWNED word (the emit clones a borrowed one) — mirror that here so
                        // `ret_of` hands callers the right ownership.
                        Kind::Str(_) => Kind::Str(Own::Owned),
                        Kind::StrList(_) => Kind::StrList(Own::Owned),
                        Kind::IntList(_) => Kind::IntList(Own::Owned),
                        Kind::DynList(_) => Kind::DynList(Own::Owned),
                        // The setcontains IntSet handle has NO entry-decode repr (a returned
                        // handle word would be mis-decoded as an Int at `compile.rs`); reject so
                        // that default is provably unreachable for IntSet. Sets aren't returned in
                        // the vertical's scope (Set.contains yields a Bool).
                        Kind::IntSet(_) => {
                            return Err(JitError::Unsupported(
                                "unboxed: Set (IntSet) return (deferred)".to_string(),
                            ));
                        }
                        // Same no-decode-repr argument as IntSet: a map-word list never escapes.
                        Kind::MapList(_) => {
                            return Err(JitError::Unsupported(
                                "unboxed: List<Map> (MapList) return (deferred)".to_string(),
                            ));
                        }
                        // DEC-520: same argument again — a list of int-list WORDS has no
                        // VM-hook decode, so it never escapes the compiled function.
                        Kind::IntListList(_) => {
                            return Err(JitError::Unsupported(
                                "unboxed: List<List<int>> (IntListList) return (deferred)"
                                    .to_string(),
                            ));
                        }
                        // W7: a Dyn return has no single-kind decode on the caller side —
                        // mirror the emit reject exactly (analyze accepts ⇒ emit accepts).
                        Kind::Dyn => {
                            return Err(JitError::Unsupported(
                                "unboxed: union (Dyn) return (deferred)".to_string(),
                            ));
                        }
                        other => other,
                    };
                    match &ret_kind {
                        None => ret_kind = Some(rk),
                        Some(prev) if *prev != rk => {
                            return Err(JitError::Unsupported(format!(
                                "unboxed: inconsistent return kinds ({prev:?} vs {rk:?})"
                            )));
                        }
                        Some(_) => {}
                    }
                    break;
                }
                other => {
                    return Err(JitError::Unsupported(format!("unboxed analyze: {other:?}")));
                }
            }
            let ran = resolved.as_ref().map_or(&code[at], |r| &r.op);
            borrows.ran(ran, at, before, &kinds, field);
            // The callee may have thrown: the `catch` sees the locals as they are now.
            if matches!(ran, Op::Call(_) | Op::CallMethod(..) | Op::CallValue(_)) {
                if let (Some(pad_ip), Some(c)) = (handler_at[at], info.thrown_class) {
                    let below = pad_height[pad_ip];
                    let entry = catch_entry(&kinds, below, c);
                    propagate(
                        &mut borrows,
                        &mut leader_state,
                        &mut work,
                        pad_ip,
                        &entry,
                        below,
                    )?;
                }
            }
            if resolved.is_some_and(|r| r.consumes_next_pop) {
                ip += 1; // the write's Pop is consumed with its SetField — the emit mirrors with skip_ip
            }
            max_depth = max_depth.max(kinds.len());
            let next = ip + 1;
            if next >= n {
                break;
            }
            if is_leader[next] {
                propagate(
                    &mut borrows,
                    &mut leader_state,
                    &mut work,
                    next,
                    &kinds,
                    kinds.len(),
                )?;
                break;
            }
            ip = next;
        }
    }
    borrows.check(program)?;
    if pad_deferred {
        // A `PushHandler` ran before any thrown class was known — every discovery above
        // still merged (that's the point of deferring), but this function cannot compile
        // until the fixpoint learns the class and re-walks it.
        return Err(JitError::Unsupported(
            "unboxed: try before any thrown class is known (fixpoint retry)".to_string(),
        ));
    }
    Ok(UbAnalysis {
        leader_state,
        max_depth,
        ret_kind,
        depth_at,
    })
}
