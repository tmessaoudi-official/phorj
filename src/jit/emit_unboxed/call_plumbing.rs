//! Call-boundary PLUMBING (M-Decomp from `emit_unboxed/mod.rs`, Invariant 13): the W9
//! borrowed-argument clone, the call-args pop (kind-checked, clone-on-borrow), and the
//! shared direct-call emission `emit_call_to` (`Op::Call`/`Op::CallValue`/every
//! HOF vertical's per-element call). Bodies moved verbatim; shared emit state arrives via [`Ec`]
//! and `use super::*` exactly as in the sibling arm files.

use super::*;

/// The W9 call-boundary CLONE of a compile-time-BORROWED str/list argument (PHP value
/// semantics: `this.field` forwarded into the next builder — passing the raw word would
/// leave the owner and the callee both freeing it). Returns the word the callee receives.
///
/// FAST PATH: a runtime-FLAT word passes through UN-cloned — flat snapshots are immutable,
/// bump-pinned for the whole run (never recycled mid-run, so no lifetime hazard wherever
/// the callee stores it), and every release of one is a no-op — "ownership" over a flat
/// word is vacuous. This is what keeps the immutable-threaded builder chain from paying a
/// boxed clone per UNCHANGED field per step (PHP pays a refcount bump there).
pub(super) fn emit_arg_clone(
    b: &mut FunctionBuilder,
    ec: &Ec,
    ub: Option<&UbHelperRefs>,
    v: ClValue,
    repr: i64,
) -> Result<ClValue, JitError> {
    let h = ub_ref(ub, "call-arg clone")?;
    let merge = b.create_block();
    b.append_block_param(merge, types::I64);
    let clone_blk = b.create_block();
    // Second pass-through: a runtime-BORROWED slot word (`x == SLOT` without OWNED) — the only
    // producers are const-interned words and bump-pinned flat elements, both pinned for the whole
    // run and release-no-op, so "ownership" over them is vacuous (the `emit_release` no-op leg). An
    // OWNED slot / untagged heap word falls through to the real clone — this spares the per-step
    // `this.tableName`/`this.tableAlias` const-string clones in a builder chain.
    let chk_slot = b.create_block();
    if repr != 2 {
        // FLAT is a list-word encoding only.
        let flat_bit = b.ins().band_imm_s(v, UB_TAG_FLAT);
        b.ins().brif(flat_bit, merge, &[v.into()], chk_slot, &[]);
    } else {
        b.ins().jump(chk_slot, &[]);
    }
    b.switch_to_block(chk_slot);
    let x = b.ins().band_imm_s(v, UB_TAG_SLOT | UB_TAG_OWNED);
    let borrowed_slot = b.ins().icmp_imm_s(IntCC::Equal, x, UB_TAG_SLOT);
    b.ins()
        .brif(borrowed_slot, merge, &[v.into()], clone_blk, &[]);
    b.switch_to_block(clone_blk);
    let reprv = b.ins().iconst(types::I64, repr);
    let call = b.ins().call(h.clone_value, &[ec.ctx, v, reprv]);
    let cv = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, cv, 0);
    ec.fault_if(b, bad, 5);
    b.ins().jump(merge, &[cv.into()]);
    b.switch_to_block(merge);
    Ok(b.block_params(merge)[0])
}

/// Pop `argc` args (top is the LAST arg) and build the callee's ABI word vector per its
/// FINAL param kinds (`pks` — slots aligned to the args; a method receiver is prepended by
/// the caller): a `Dyn` param takes TWO words (payload, tag) — a concrete argument gets a
/// constant tag (float args bitcast to their bits), a forwarded Dyn reads its tag from the
/// enum-tag space. Every other param takes the single-word move rules (an Owned/const
/// string or list MOVES into the callee — the word crosses as a plain i64; the callee's
/// single-use-moved param owns it; a BORROWED one CLONES first, W9 — mirrors the analyze
/// arms exactly), rejecting kinds that can't cross one-i64-per-arg (an owned map param takes no
/// borrowed word — no clone repr; instance handles, register-pair enums, static `Fn`s). A LENT
/// list or map param (`Borrowed` in `pks`) takes the word as it is.
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn pop_call_args(
    b: &mut FunctionBuilder,
    ec: &Ec,
    ub: Option<&UbHelperRefs>,
    vars: &[Variable],
    fvars: &[Variable],
    evars: &[Variable],
    kinds: &mut Vec<Kind>,
    argc: usize,
    pks: &[Kind],
) -> Result<CallArgs, JitError> {
    // Collected LAST-arg-first as (words…) per arg, then flattened in declaration order.
    let mut rev: Vec<Vec<ClValue>> = Vec::with_capacity(argc);
    let mut lent = Vec::new();
    for i in 0..argc {
        let pk = pks
            .get(argc - 1 - i)
            .copied()
            .ok_or_else(|| JitError::Codegen("unboxed: call pks underflow".to_string()))?;
        let (v, k) = ub_pop(b, vars, fvars, kinds)?;
        if pk == Kind::Dyn {
            let (payload, tag) = match k {
                Kind::Dyn => (v, b.use_var(evars[kinds.len()])),
                Kind::Int => (v, b.ins().iconst(types::I64, 0)),
                Kind::Float => {
                    let bits = b.ins().bitcast(types::I64, MemFlagsData::new(), v);
                    (bits, b.ins().iconst(types::I64, 1))
                }
                Kind::Bool => (v, b.ins().iconst(types::I64, 2)),
                // The Dyn takes the word (Owned moves in; a const word's frees no-op; a
                // Borrowed one clones first — W9).
                Kind::Str(Own::Owned) | Kind::Str(Own::ConstBorrow) => {
                    (v, b.ins().iconst(types::I64, DYN_TAG_STR))
                }
                Kind::Str(Own::Borrowed) => {
                    let cv = emit_arg_clone(b, ec, ub, v, 2)?;
                    (cv, b.ins().iconst(types::I64, DYN_TAG_STR))
                }
                other => {
                    return Err(JitError::Unsupported(format!(
                        "unboxed: {other:?} argument into a Dyn param (deferred)"
                    )));
                }
            };
            rev.push(vec![payload, tag]);
            continue;
        }
        let lends = matches!(
            pk,
            Kind::IntList(Own::Borrowed)
                | Kind::StrList(Own::Borrowed)
                | Kind::StrIntMap(Own::Borrowed)
        );
        if lends {
            if !k.is_handle() {
                return Err(JitError::Codegen(format!("unboxed: {k:?} argument lent")));
            }
            if k.is_owned_handle() {
                lent.push(v);
            }
            rev.push(vec![v]);
            continue;
        }
        if pk == Kind::Unknown && k.is_handle() {
            return Err(JitError::Codegen(format!(
                "unboxed: a {k:?} argument nobody would free"
            )));
        }
        let v = match k {
            // Owned words MOVE; const words pass as-is (their frees no-op).
            Kind::Str(Own::Owned)
            | Kind::Str(Own::ConstBorrow)
            | Kind::StrList(Own::Owned)
            | Kind::StrList(Own::ConstBorrow)
            | Kind::IntList(Own::Owned)
            | Kind::IntList(Own::ConstBorrow)
            | Kind::StrIntMap(Own::Owned)
            | Kind::DynList(Own::Owned)
            | Kind::DynList(Own::ConstBorrow) => v,
            // W9: the borrowed word clones into a fresh Owned handle the callee may consume.
            Kind::Str(Own::Borrowed) => emit_arg_clone(b, ec, ub, v, 2)?,
            Kind::StrList(Own::Borrowed) => emit_arg_clone(b, ec, ub, v, 3)?,
            Kind::IntList(Own::Borrowed) => emit_arg_clone(b, ec, ub, v, 4)?,
            Kind::DynList(Own::Borrowed) => emit_arg_clone(b, ec, ub, v, 5)?,
            // A Dyn arg into a NON-Dyn param would cross as one word and silently drop its
            // tag — impossible post-fixpoint (Dyn absorbs at the join), reject defensively.
            Kind::Dyn => {
                return Err(JitError::Unsupported(
                    "unboxed: Dyn argument into a non-Dyn param (deferred)".to_string(),
                ));
            }
            // SPIKE (DEC-444): a FUNCTION argument carries its target in its compile-time KIND
            // (`Kind::Fn(f)`), so the runtime word is the same filler `arm_call_value` discards
            // (`_fv`). Pass it through unchanged — the callee's `CallValue` reads the identity off
            // the kind, never off the word. Nothing is allocated, cloned or freed, so this crosses
            // no ownership boundary.
            Kind::Fn(_) => v,
            // Every ABI param is one i64 word, so a float crosses as its bits (the callee's entry
            // bitcasts it back, and a float RETURN takes the same path in `emit_call_to`). Passing the
            // raw f64 failed the verifier for every float the caller computed (`h(g(y))`), so such a
            // graph never compiled (JIT-FIXPOINT-PLACEHOLDER-INT, deep review 2026-12-09).
            Kind::Float => b.ins().bitcast(types::I64, MemFlagsData::new(), v),
            k if k.is_handle() || k == Kind::EnumInt => {
                return Err(JitError::Unsupported(
                    "unboxed: handle/enum argument to Call (deferred)".to_string(),
                ));
            }
            _ => v,
        };
        rev.push(vec![v]);
    }
    rev.reverse();
    Ok(CallArgs {
        words: rev.into_iter().flatten().collect(),
        lent,
        receiver: None,
    })
}

/// The argument words of a call, in declaration order.
#[derive(Default)]
pub(super) struct CallArgs {
    pub(super) words: Vec<ClValue>,
    /// Those the callee was only lent and nothing holds any longer: freed when it is back.
    lent: Vec<ClValue>,
    /// The object the method is called on, when it dies with the call: a throw frees it here, a return at the
    /// call site.
    pub(super) receiver: Option<(ClValue, Kind)>,
}

impl From<Vec<ClValue>> for CallArgs {
    fn from(words: Vec<ClValue>) -> Self {
        CallArgs {
            words,
            ..CallArgs::default()
        }
    }
}

/// Everything a call site / `Throw` needs to route a THROWN payload (code 6): the tables for
/// kind-directed unwind releases, the helpers, and the active catch pad (`None` = the throw
/// leaves this frame as `(payload, 6)`). `pad` = (pad block, pad stack height).
pub(super) struct ThrowSite<'a> {
    pub(super) program: &'a BytecodeProgram,
    pub(super) info: &'a UbGraphInfo,
    pub(super) h: &'a UbHelperRefs,
    /// The tags of the union cells (`Kind::Dyn`).
    pub(super) evars: &'a [Variable],
    pub(super) pad: Option<(Block, usize)>,
    /// The chain of appends the call is a part of: a throw undoes it.
    pub(super) open: Option<OpenChain>,
}

/// The shared direct-call emission (`Op::Call` and `Op::CallValue` on a static `Fn`): reproduce
/// the VM's pre-push depth guard, native-call the callee's FuncId with `depth + 1` + the args,
/// propagate the callee's `(value, code)` — code != 0 ⇒ the whole graph redoes on the VM.
#[allow(clippy::too_many_arguments)] // emit plumbing, same shape as build_body_unboxed
pub(super) fn emit_call_to(
    b: &mut FunctionBuilder,
    ec: &Ec,
    ub: Option<&UbHelperRefs>,
    fn_refs: &[Option<FuncRef>],
    ctx: ClValue,
    depth: ClValue,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    callee: usize,
    cargs: impl Into<CallArgs>,
    ret: Kind,
    throwing: Option<ThrowSite<'_>>,
) -> Result<(), JitError> {
    let callee_ref = fn_refs
        .get(callee)
        .copied()
        .flatten()
        .ok_or_else(|| JitError::Codegen(format!("unboxed: call to uncompiled fn {callee}")))?;
    // Pending speculation is flushed BEFORE the call: an argument may be a wrapped (overflowed)
    // value the VM never produced, and the callee starts with its own clear sticky, so it would
    // run on it (an unbounded loop where the VM faults: JIT-CALL-BEFORE-STICKY-CHECK, deep review
    // 2026-12-09). T-13: sticky is checked at every back-edge, every Return AND every call. Every
    // user-function call (Call, CallValue, CallMethod, the HOF per-element calls) comes here. It
    // shares the depth guard's branch (both redo on the VM with code 5), so a call still pays one
    // branch, as before the check (fib(38): no difference outside the noise, 2026-12-09).
    let dmax = b.ins().iconst(types::I64, MAX_CALL_DEPTH as i64);
    let too_deep = b.ins().icmp(IntCC::SignedGreaterThanOrEqual, depth, dmax);
    match ec.sticky {
        Some(sv) => {
            let s = b.use_var(sv);
            let deep = b.ins().uextend(types::I64, too_deep);
            let redo = b.ins().bor(s, deep);
            ec.fault_if(b, redo, 5); // pending overflow or stack overflow → redo on VM (code 5)
        }
        None => ec.fault_if(b, too_deep, 5), // ovf-spec: stack-overflow → redo on VM (code 5)
    }
    let d1 = b.ins().iadd_imm_s(depth, 1);
    let cargs = cargs.into();
    let mut call_args: Vec<ClValue> = Vec::with_capacity(cargs.words.len() + 2);
    call_args.push(ctx);
    call_args.push(d1);
    call_args.extend(cargs.words);
    let call = b.ins().call(callee_ref, &call_args);
    let results = b.inst_results(call);
    let (value, ccode) = (results[0], results[1]);
    // Before the code is looked at: a call that threw is done with them too.
    if !cargs.lent.is_empty() {
        let h = ub_ref(ub, "a lent argument")?;
        for word in cargs.lent {
            emit_release(b, ec, h, word);
        }
    }
    let cont = b.create_block();
    let fx = ec.fault_exit;
    match throwing {
        // Non-throwing graph: code 0 or 5 only — the 2-way fast dispatch.
        None => {
            let is_fault = b.ins().icmp_imm_s(IntCC::NotEqual, ccode, 0);
            b.ins().brif(is_fault, fx, &[ccode.into()], cont, &[]);
        }
        // Throwing graph: 0 → continue; 6 → route the thrown payload (unwind to the active
        // pad, or forward `(payload, 6)` out of this frame); else → fault-exit (redo on VM).
        Some(ts) => {
            let not_ok = b.create_block();
            let is_fault = b.ins().icmp_imm_s(IntCC::NotEqual, ccode, 0);
            b.ins().brif(is_fault, not_ok, &[], cont, &[]);
            b.switch_to_block(not_ok);
            let thrown_blk = b.create_block();
            let is_thrown = b.ins().icmp_imm_s(IntCC::Equal, ccode, 6);
            b.ins()
                .brif(is_thrown, thrown_blk, &[], fx, &[ccode.into()]);
            b.switch_to_block(thrown_blk);
            // Pending speculation: the VM-truth faulted at the earlier arith BEFORE this call
            // ever ran — redo wins over the throw (checked only on this cold path).
            if let Some(sv) = ec.sticky {
                let s = b.use_var(sv);
                ec.fault_if(b, s, 5);
            }
            if let Some(chain) = ts.open {
                chain.undo(b, ec, ts.h, vars);
            }
            if let Some((word, k)) = cargs.receiver {
                release_kinded(b, ec, ts.h, word, k, ts.program, ts.info, None);
            }
            match ts.pad {
                Some((pad_blk, pad_h)) => {
                    // The VM's unwind truncates to the handler height and pushes the payload.
                    emit_unwind_releases(
                        b,
                        ec,
                        ts.h,
                        (vars, ts.evars),
                        kinds,
                        pad_h,
                        ts.program,
                        ts.info,
                    );
                    b.def_var(vars[pad_h], value);
                    b.ins().jump(pad_blk, &[]);
                }
                None => {
                    // Frame teardown: everything owned dies; the payload leaves as (value, 6).
                    emit_unwind_releases(
                        b,
                        ec,
                        ts.h,
                        (vars, ts.evars),
                        kinds,
                        0,
                        ts.program,
                        ts.info,
                    );
                    b.ins().return_(&[value, ccode]);
                }
            }
        }
    }
    b.switch_to_block(cont);
    // The callee's fixpoint return kind (Int for pure-int; an instance-returning ctor hands its OWNED
    // handle across). A Float return travels as i64 bits over the uniform ABI → bitcast back to F64.
    let value = if ret == Kind::Float {
        b.ins().bitcast(types::F64, MemFlagsData::new(), value)
    } else {
        value
    };
    ub_push(b, vars, fvars, kinds, value, ret)
}

/// `Op::CallValue` on a static `Fn` (the closurecall vertical's call site): peek the target
/// UNDER the args so the callee's ABI param kinds drive the arg pop (a Dyn param takes a
/// (payload, tag) pair even when this site passes a concrete scalar), then the shared direct
/// call. Body moved verbatim from the dispatch loop (M-Decomp, Invariant 13).
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn arm_call_value(
    b: &mut FunctionBuilder,
    ec: &Ec,
    ub_refs: Option<&UbHelperRefs>,
    fn_refs: &[Option<FuncRef>],
    ctx: ClValue,
    depth: ClValue,
    vars: &[Variable],
    fvars: &[Variable],
    evars: &[Variable],
    kinds: &mut Vec<Kind>,
    program: &BytecodeProgram,
    info: &UbGraphInfo,
    argc: usize,
    ts: Option<ThrowSite>,
) -> Result<(), JitError> {
    let fk_peek = *kinds
        .get(kinds.len().wrapping_sub(argc + 1))
        .ok_or_else(|| {
            JitError::Codegen("unboxed: CallValue underflow past analyze".to_string())
        })?;
    let Kind::Fn(f_peek) = fk_peek else {
        return Err(JitError::Unsupported(format!(
            "unboxed: CallValue on {fk_peek:?} (deferred)"
        )));
    };
    let pks = abi_param_kinds(program, info, f_peek);
    let cargs = pop_call_args(b, ec, ub_refs, vars, fvars, evars, kinds, argc, &pks)?;
    let (_fv, fk) = ub_pop(b, vars, fvars, kinds)?;
    let Kind::Fn(f) = fk else {
        return Err(JitError::Unsupported(format!(
            "unboxed: CallValue on {fk:?} (deferred)"
        )));
    };
    if program.functions[f].arity != argc {
        return Err(JitError::Codegen(
            "unboxed: CallValue arity mismatch past analyze".to_string(),
        ));
    }
    emit_call_to(
        b,
        ec,
        ub_refs,
        fn_refs,
        ctx,
        depth,
        vars,
        fvars,
        kinds,
        f,
        cargs,
        info.ret_of(f),
        ts,
    )
}

/// `Op::Call` — self OR cross-function direct call: pop the callee's `arity` args per its
/// FINAL ABI param kinds (a Dyn param takes TWO words), then the shared direct-call emission
/// (depth guard + native call + fault propagation). Body moved verbatim from the dispatch
/// loop (M-Decomp, Invariant 13).
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn arm_call(
    b: &mut FunctionBuilder,
    ec: &Ec,
    ub_refs: Option<&UbHelperRefs>,
    fn_refs: &[Option<FuncRef>],
    ctx: ClValue,
    depth: ClValue,
    vars: &[Variable],
    fvars: &[Variable],
    evars: &[Variable],
    kinds: &mut Vec<Kind>,
    program: &BytecodeProgram,
    info: &UbGraphInfo,
    callee: usize,
    ts: Option<ThrowSite>,
) -> Result<(), JitError> {
    let arity = program.functions[callee].arity;
    let pks = abi_param_kinds(program, info, callee);
    let cargs = pop_call_args(b, ec, ub_refs, vars, fvars, evars, kinds, arity, &pks)?;
    emit_call_to(
        b,
        ec,
        ub_refs,
        fn_refs,
        ctx,
        depth,
        vars,
        fvars,
        kinds,
        callee,
        cargs,
        info.ret_of(callee),
        ts,
    )
}
