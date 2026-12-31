//! How a native runs: [`NativeEval`] and the invokers a backend hands it (split out of `native/mod.rs`,
//! Invariant 13).

use super::{registry, ClassTables};
use crate::value::Value;
use std::sync::OnceLock;

/// A backend's re-entrant closure invoker, handed to a [`NativeEval::HigherOrder`] body: given a
/// `Value::Closure` and its call arguments, run it on the calling backend and return its result (or
/// a fault as a plain `String`, the backend-shared contract). The interpreter wraps `call_closure`;
/// the VM wraps `call_closure_value` (a nested `run_until` over the shared `exec_op`).
///
/// Args are a BORROWED SLICE, not an owned `Vec` (perf, 2026-08-01). This is the per-element path for
/// every higher-order native, so an owned `Vec` meant one heap allocation per list element / per file
/// line purely to hand over one or two values; `&[x.clone()]` is a stack temporary instead. The VM
/// clones straight onto its operand stack and allocates nothing; the interpreter still needs an owned
/// `Vec` for `call_closure`, so it pays the same single allocation it always did.
pub type ClosureInvoker<'a> = dyn FnMut(&Value, &[Value]) -> Result<Value, String> + 'a;

/// A backend's re-entrant **capturing** closure invoker, handed to a [`NativeEval::Capturing`] body
/// (`Core.Output.capture`, DEC-220-S3): given a zero-arg `Value::Closure`, run it on the calling
/// backend and return the STRING it appended to the program output buffer while running (the closure's
/// `Output.*` output), diverted out of the buffer via `out.split_off(start)`. Unlike [`ClosureInvoker`]
/// (which returns the closure's *value*), this returns the *captured output*; the split_off happens in
/// each backend arm (interpreter/VM) — the one spot with both the output buffer and the closure runner
/// borrowed together — so the native body itself never touches `out`. A closure fault propagates as a
/// plain `String` (the backend-shared contract), exactly like the higher-order path.
pub type CapturingInvoker<'a> = dyn FnMut(&Value) -> Result<String, String> + 'a;

/// How a native computes its result (M-RT S7b-3). Most natives are [`Pure`](NativeEval::Pure): a
/// function of their argument values, threading the program output buffer so a side-effecting native
/// (`Output.printLine`) can append to it. A [`HigherOrder`](NativeEval::HigherOrder) native instead
/// needs to *call back* into the calling backend to invoke a `Value::Closure` argument
/// (`Core.List.map`/`filter`/`reduce`); the backend supplies the invoker so the one `eval` body
/// drives both the interpreter and the VM — exactly the parity discipline of the pure path. Both
/// variants are `fn` pointers, so the enum stays `Copy` (a `CallNative` dispatch reads it by value,
/// ending the registry borrow before the invoker captures the backend).
#[derive(Clone, Copy)]
pub enum NativeEval {
    /// `(args, out) -> result`. Arguments arrive in source order; `out` is the program's output
    /// buffer (ignored by pure natives, appended to by side-effecting ones).
    Pure(fn(&[Value], &mut String) -> Result<Value, String>),
    /// `(args) -> result`: the first argument is a collection the native changes and hands back
    /// (`List.append`, `Map.set`, `Set.add`). The value stays immutable for the program: storage held
    /// by this argument alone is reused, shared storage is copied first. A backend about to store the
    /// result where the argument came from releases that place before the call (`vm::reuse`, the
    /// tree-walker's `reuse`), so the argument is the only reference. Contract: such a native writes
    /// no output and runs no program code. After a failure the place gets the first argument back as
    /// the native left it: as it was, except that `Core.Native.FileSystem.splitLines`, out of memory,
    /// leaves a list with lines of both chunks.
    Update(fn(&mut [Value]) -> Result<Value, String>),
    /// `(args, invoke) -> result`, where `invoke(closure, call_args)` executes a `Value::Closure`
    /// on the calling backend and returns its value. The native never touches the output buffer
    /// directly — any side effect happens inside the invoked closure.
    HigherOrder(fn(&[Value], &mut ClosureInvoker) -> Result<Value, String>),
    /// `(args, tables) -> result` (M-Reflect Tier-2): a native that needs the program's static class
    /// hierarchy, which a runtime `Value` doesn't carry (`Core.Reflection.interfaces`/`parents`/…). The
    /// backend supplies a [`ClassTables`] built once from the program. The transpiler emits the same
    /// table as a PHP static map, so the result is byte-identical by construction (both sides read the
    /// one `ClassTables`, never PHP's `class_*`/`get_class_methods` builtins with their own semantics).
    Reflective(fn(&[Value], &ClassTables) -> Result<Value, String>),
    /// `(args, capture) -> result` (DEC-220-S3, `Core.Output.capture`): a higher-order native that runs
    /// a zero-arg closure and needs the STRING it appended to the output buffer, not the closure's
    /// value. `capture(closure)` runs it on the calling backend and returns that captured output
    /// (`out.split_off(start)`); the native wraps it into the result `Value`. Distinct from
    /// [`HigherOrder`](NativeEval::HigherOrder) precisely by the invoker's return (captured output vs
    /// closure value) — the reason a new variant + [`CapturingInvoker`] exists. Transpiles to a gated
    /// `__phorj_capture($fn){ ob_start(); $fn(); return ob_get_clean(); }`, byte-identical for the
    /// happy path (a closure that prints and returns).
    Capturing(fn(&[Value], &mut CapturingInvoker) -> Result<Value, String>),
}

/// Whether some [`NativeEval::Update`] native has this bare name: the tree-walker's cheap first test
/// before it resolves an assigned call.
pub(crate) fn may_update(name: &str) -> bool {
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES
        .get_or_init(|| {
            registry()
                .iter()
                .filter(|n| matches!(n.eval, NativeEval::Update(_)))
                .map(|n| n.name)
                .collect()
        })
        .contains(&name)
}
