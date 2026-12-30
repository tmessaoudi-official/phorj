//! `Core.Test` — unit-test assertions (M-Test T2). Each assertion is an ordinary native: it returns
//! `unit` on success and **faults** on failure (a plain `Err(String)`, which the backends turn into a
//! runtime fault). The `phg test` runner (M-Test T3) catches that fault per-`test` block, records a
//! failure, and continues — so a failed assertion reads exactly like any other fault, with the
//! Slice-1 stack trace, and needs no new control-flow concept.
//!
//! These natives are `pure` (deterministic) but only meaningful inside a `test` block run by
//! `phg test`; they never appear in a byte-identity `examples/` program, so the PHP oracle never
//! exercises them. The `php` emission exists only for a future `--emit-phpunit` bridge (D4) and uses
//! PHP 8's `throw` expression; it is **not** byte-identity-gated.

use crate::native::*;
use crate::types::Ty;
use crate::value::{alloc, Value};
use Shown::{Of, Text};

/// The message of a failed assertion, or the fault when there is no memory for it: `parts` one after
/// the other, a value in its display form, or as its type name when it has none (e.g. a class instance).
fn failed(parts: &[Shown]) -> Result<Value, String> {
    let mut out = String::from("assertion failed: ");
    for part in parts {
        match part {
            Shown::Text(s) => alloc::push_str(&mut out, s)?,
            Shown::Of(Value::Str(s)) => alloc::push_str(&mut out, s)?,
            Shown::Of(v) => match v.as_display() {
                Some(s) => alloc::push_str(&mut out, &s)?,
                None => out.push_str(&format!("<{}>", v.type_name())),
            },
        }
    }
    Err(out)
}

enum Shown<'a> {
    Text(&'a str),
    Of(&'a Value),
}

pub(super) fn test_assert(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Bool(c), Value::Str(msg)] => {
            if *c {
                Ok(Value::Unit)
            } else {
                failed(&[Text(msg)])
            }
        }
        _ => Err("Test.assert expects (bool, string)".into()),
    }
}

pub(super) fn test_assert_true(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Bool(true)] => Ok(Value::Unit),
        [Value::Bool(false)] => Err("assertion failed: expected true, got false".into()),
        _ => Err("Test.assertTrue expects (bool)".into()),
    }
}

pub(super) fn test_assert_false(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Bool(false)] => Ok(Value::Unit),
        [Value::Bool(true)] => Err("assertion failed: expected false, got true".into()),
        _ => Err("Test.assertFalse expects (bool)".into()),
    }
}

pub(super) fn test_assert_equals(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // Value equality via the shared `eq_val` kernel (the same equality `==` uses), so the two
        // backends agree. The message names both operands without claiming which is "expected".
        [a, b] => {
            if a.equals(b)? {
                Ok(Value::Unit)
            } else {
                failed(&[Of(a), Text(" is not equal to "), Of(b)])
            }
        }
        _ => Err("Test.assertEquals expects (T, T)".into()),
    }
}

pub(super) fn test_assert_not_equals(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [a, b] => {
            if a.equals(b)? {
                failed(&[Of(a), Text(" is unexpectedly equal to "), Of(b)])
            } else {
                Ok(Value::Unit)
            }
        }
        _ => Err("Test.assertNotEquals expects (T, T)".into()),
    }
}

pub(super) fn test_assert_null(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Null] => Ok(Value::Unit),
        [v] => failed(&[Text("expected null, got "), Of(v)]),
        _ => Err("Test.assertNull expects (T?)".into()),
    }
}

pub(super) fn test_assert_not_null(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Null] => Err("assertion failed: expected non-null, got null".into()),
        [_] => Ok(Value::Unit),
        _ => Err("Test.assertNotNull expects (T?)".into()),
    }
}

/// `Test.assertFaults(() -> T)` (M-Test T4) — runs the closure and **passes iff it faults**. A
/// `HigherOrder` native: the backend supplies `call`, which runs a `Value::Closure` and returns
/// `Err` for a fault (the dual of "must not fault" is just running the code directly — an uncaught
/// fault fails the test). The closure's normal return value is discarded.
pub(super) fn test_assert_faults(
    args: &[Value],
    call: &mut ClosureInvoker,
) -> Result<Value, String> {
    match args {
        [f] => match call(f, &[]) {
            Err(_fault) => Ok(Value::Unit),
            Ok(_v) => {
                Err("assertion failed: expected the closure to fault, but it returned".into())
            }
        },
        _ => Err("Test.assertFaults expects (() -> T)".into()),
    }
}

/// The `Core.Test` registry entries (M-Test T2). All `pure` (deterministic) but only used by the
/// `phg test` runner — never in a byte-identity example, so never seen by the PHP oracle.
pub fn test_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.Test",
            name: "assert",
            params: vec![Ty::Bool, Ty::String],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert),
            lift_from: &[],
            php: |a| {
                format!(
                    "({} ? null : throw new \\Error('assertion failed: ' . {}))",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertTrue",
            params: vec![Ty::Bool],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert_true),
            lift_from: &[],
            php: |a| {
                format!(
                    "({} ? null : throw new \\Error('assertion failed: expected true, got false'))",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertFalse",
            params: vec![Ty::Bool],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert_false),
            lift_from: &[],
            php: |a| {
                format!(
                    "(!{} ? null : throw new \\Error('assertion failed: expected false, got true'))",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertEquals",
            params: vec![Ty::Param("T".into()), Ty::Param("T".into())],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert_equals),
            lift_from: &[],
            php: |a| {
                format!(
                    "(({}) == ({}) ? null : throw new \\Error('assertion failed: values not equal'))",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertNotEquals",
            params: vec![Ty::Param("T".into()), Ty::Param("T".into())],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert_not_equals),
            lift_from: &[],
            php: |a| {
                format!(
                    "(({}) != ({}) ? null : throw new \\Error('assertion failed: values unexpectedly equal'))",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertNull",
            // A plain generic `T` (not `T?`): like PHPUnit, `assertNull` accepts any value — the eval
            // checks for `null` at runtime. (The native-generic unifier binds `T` from the argument;
            // a `T?` param would reject a non-optional argument since it does not widen on binding.)
            params: vec![Ty::Param("T".into())],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert_null),
            lift_from: &[],
            php: |a| {
                format!(
                    "(({}) === null ? null : throw new \\Error('assertion failed: expected null'))",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertNotNull",
            params: vec![Ty::Param("T".into())],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(test_assert_not_null),
            lift_from: &[],
            php: |a| {
                format!(
                    "(({}) !== null ? null : throw new \\Error('assertion failed: expected non-null'))",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.Test",
            name: "assertFaults",
            // `() -> T`: a zero-arg closure returning any T. `T` is inferred from the closure's
            // declared/inferred return type (the native-generic path), though the value is discarded.
            params: vec![Ty::Function(
                vec![],
                Box::new(Ty::Param("T".into())),
                Vec::new(),
            )],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::HigherOrder(test_assert_faults),
            lift_from: &[],
            php: |a| {
                // Bridge-only (never byte-identity-gated): run the closure; pass iff it throws.
                format!(
                    "(function($__f) {{ try {{ $__f(); }} catch (\\Throwable $__e) {{ return null; }} throw new \\Error('assertion failed: expected the closure to fault'); }})({})",
                    parg(a, 0)
                )
            },
        },
    ]
}
