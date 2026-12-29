//! A comparison with `null` took its whole function off the JIT (PERF-LOSS-COALESCEOR,
//! PERF-LOSS-THROWEXPR). Native code holds no `null` at all, so the comparison of a value whose kind is
//! known is a constant, and a call that is given a `null` runs on the VM.

use super::*;

/// What `main` prints, the same with the JIT and without it, and how many calls ran natively.
pub(super) fn agreed(functions: &str, main: &str) -> (String, usize) {
    let program = compile_source(&format!(
        "package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind; \
         {functions} #[Entry(kind: EntryKind.Cli)] function main(): void {{ {main} }}"
    ));
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("jit run");
    let vm = crate::vm::Vm::new(&program).run().expect("vm run");
    assert_eq!(native, vm, "{functions}");
    let hits = cache.borrow().hits as usize;
    (vm.strip_suffix('\n').unwrap_or(&vm).to_string(), hits)
}

/// A loop that adds `call` up, `n` times, run once.
fn summed(functions: &str, call: &str) -> (String, usize) {
    agreed(
        &format!(
            "{functions} function work(int n): int {{ mutable int acc = 0; mutable int i = 0; \
             while (i < n) {{ acc = acc + {call}; i = i + 1; }} return acc; }}"
        ),
        "Output.printLine(\"{work(50)}\");",
    )
}

#[test]
fn a_default_for_an_absent_value_runs_natively() {
    let (out, hits) = summed(
        "function orZero(int? n): int { return n ?? 0; }",
        "orZero(i % 7)",
    );
    assert_eq!((out.as_str(), hits), ("147", 1));
    let (out, hits) = summed(
        "function orOne(bool? b): bool { return b ?? true; } \
         function pick(bool b): int { if (b) { return 1; } return 5; }",
        "pick(orOne(i % 2 == 0))",
    );
    assert_eq!((out.as_str(), hits), ("150", 1));
}

#[test]
fn a_bound_optional_runs_natively() {
    let (out, hits) = summed(
        "function half(int? n): int { if (var x = n) { return x / 2; } return -1000; }",
        "half(i)",
    );
    assert_eq!((out.as_str(), hits), ("600", 1));
    let (out, hits) = summed("function sure(int? n): int { return n!; }", "sure(i)");
    assert_eq!((out.as_str(), hits), ("1225", 1));
}

#[test]
fn a_string_with_a_default_runs_natively() {
    let (out, hits) = agreed(
        "function name(string? s): string { return s ?? \"none\"; } \
         function work(int n): string { mutable string out = \"\"; mutable int i = 0; \
           while (i < n) { out = out + name(\"a name that is longer than an inline string {i};\"); \
             i = i + 1; } return out; }",
        "Output.printLine(work(3));",
    );
    let part = |i: usize| format!("a name that is longer than an inline string {i};");
    assert_eq!(out, format!("{}{}{}", part(0), part(1), part(2)));
    assert_eq!(hits, 1);
}

#[test]
fn a_throw_for_an_absent_value_runs_natively() {
    let (out, hits) = agreed(
        "class MissError implements Error { constructor(public string message) {} } \
         function orThrow(int? n): int throws MissError { return n ?? throw new MissError(\"none\"); } \
         function work(int n): int throws MissError { mutable int acc = 0; mutable int i = 0; \
           while (i < n) { acc = acc + orThrow(i % 7)?; i = i + 1; } return acc; }",
        "try { Output.printLine(\"{work(50)}\"); } catch (MissError e) { Output.printLine(e.message); }",
    );
    assert_eq!((out.as_str(), hits), ("147", 1));
}

/// The entry itself takes the value: its kind is the declared one, and a `null` goes to the VM.
#[test]
fn an_entry_that_takes_an_optional_runs_natively() {
    let many = |call: &str, last: &str| {
        format!(
            "mutable int i = 0; while (i < 200) {{ Output.printLine(\"{{{call}}}\"); i = i + 1; }} \
             Output.printLine(\"{{{last}}}\"); Output.printLine(\"{{{last}}}\");"
        )
    };
    for (function, call, last, tail) in [
        (
            "function f(int? n): int { return n ?? -9; }",
            "f(i)",
            "f(null)",
            "199\n-9\n-9",
        ),
        (
            "function f(float? n): float { return n ?? 0.5; }",
            "f(i as float)",
            "f(null)",
            "199\n0.5\n0.5",
        ),
        (
            "function f(bool? n): bool { return n ?? true; }",
            "f(i < 100)",
            "f(null)",
            "false\ntrue\ntrue",
        ),
        (
            "function f(string? n): string { return n ?? \"no\"; }",
            "f(\"text {i}\")",
            "f(null)",
            "text 199\nno\nno",
        ),
        (
            "function f(string? n): string { return n ?? \"\"; }",
            "f(\"\")",
            "f(null)",
            "\n\n",
        ),
        (
            "function f(string? n): int { if (var x = n) { return 1; } return 2; }",
            "f(\"text {i}\")",
            "f(null)",
            "1\n2\n2",
        ),
        (
            "function f(int? n): int { if (var x = n) { return -x; } return 2; }",
            "f(i)",
            "f(null)",
            "-199\n2\n2",
        ),
        (
            "function f(int? n, int? m): int { return (n ?? 1) * (m ?? 1); }",
            "f(i, i)",
            "f(null, 7)",
            "39601\n7\n7",
        ),
    ] {
        let (out, hits) = agreed(function, &many(call, last));
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines[lines.len() - 3..].join("\n"), tail, "{function}");
        assert!(hits > 100, "{function}: {hits} native runs");
    }
}

/// A `null` never enters native code. `twice` hands its parameter on, whose kind it does not know, and
/// also gives `orNine` a number, so `orNine` is compiled for a number.
#[test]
fn a_null_argument_runs_on_the_vm() {
    let functions = "function orNine(int? n): int { return n ?? 9; } \
         function twice(int? n, int times): int { mutable int acc = 0; mutable int i = 0; \
           while (i < times) { acc = acc + orNine(n) + orNine(i); i = i + 1; } return acc; }";
    let (out, hits) = agreed(
        functions,
        "Output.printLine(\"{twice(5, 4)} {twice(0, 4)}\");",
    );
    assert_eq!(out, "26 6");
    assert_eq!(hits, 2, "`twice` runs natively for numbers");
    let (out, hits) = agreed(
        functions,
        "Output.printLine(\"{twice(null, 4)} {twice(5, 4)}\");",
    );
    assert_eq!(out, "42 26");
    // `twice(5, 4)`, and of `twice(null, 4)` on the VM each `orNine(i)` but no `orNine(null)`.
    assert_eq!(hits, 1 + 4);
}

/// The same where the `null` waits in a local of a loop in `main`.
#[test]
fn a_loop_beside_a_null_local_is_right() {
    let (out, _) = agreed(
        "function orNine(int? n): int { return n ?? 9; }",
        "int? none = null; int? some = 4; mutable int acc = 0; mutable int i = 0; \
         while (i < 40) { acc = acc + (none ?? 1) + (some ?? 100) + orNine(none) + orNine(some); \
           i = i + 1; } Output.printLine(\"{acc}\");",
    );
    assert_eq!(out, "720");
}

/// A `null` that is no operand of a comparison: given back, handed on, kept in a local.
#[test]
fn a_function_that_makes_a_null_runs_on_the_vm() {
    let (out, _) = agreed(
        "function orNine(int? n): int { return n ?? 9; } \
         function none(int k): int? { return null; } \
         function hands(int k): int { return orNine(null) + k; } \
         function keeps(int k): int { mutable int? n = null; mutable int i = 0; \
           while (i < k) { n = i; i = i + 1; } return n ?? 50; }",
        "mutable int i = 0; while (i < 5) { \
           Output.printLine(\"{orNine(none(i))} {hands(i)} {keeps(i)}\"); i = i + 1; }",
    );
    assert_eq!(out, "9 9 50\n9 10 0\n9 11 1\n9 12 2\n9 13 3");
}

/// What a comparison with `null` takes off the stack is not freed, so an operand that would have to be
/// is refused; so is one nothing is known about.
#[test]
fn only_an_operand_nobody_frees_is_compared_with_null() {
    let test = |k: Kind| null_test(&[k, Kind::NullMark], &Op::Ne);
    for k in [Kind::Int, Kind::Float, Kind::Bool, Kind::Str(Own::Borrowed)] {
        assert!(matches!(test(k), Some(Ok(true))), "{k:?}");
    }
    for k in [Kind::Str(Own::Owned), Kind::IntList(Own::Owned)] {
        assert!(matches!(test(k), Some(Err(_))), "{k:?}");
    }
    assert!(matches!(
        null_test(&[Kind::NullMark], &Op::Eq),
        Some(Err(_))
    ));
    assert!(null_test(&[Kind::Int, Kind::Int], &Op::Eq).is_none());
}
