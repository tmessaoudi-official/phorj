//! The JIT defects the 2026-12-09 deep review found (queue § E, JIT-* rows; DEC-646 fixes them right
//! after the UFCS P0). Each program is valid, checks clean, and printed a different value, panicked
//! (exit 101) or hung under `phg run` while `--no-jit`, the tree-walker and PHP agreed. Every test pins
//! the oracle's exact output as well as JIT == oracle, so a fix that made both legs wrong the same way
//! still fails.

const HEAD: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
                    import Core.Output; import Core.String; import Core.Map;\n";

fn program(body: &str, main_expr: &str) -> String {
    format!(
        "{HEAD}{body}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{{main_expr}}}\"); }}"
    )
}

/// [`agree`] on a worker thread, failing after `secs` instead of hanging the suite: for the shapes
/// whose defect was a hang (the worker is left behind; the test fails loudly).
fn agree_within(secs: u64, src: String, want: Result<&'static str, &'static str>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = src.clone();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| agree(&worker, want));
        let _ = tx.send(r);
    });
    match rx.recv_timeout(std::time::Duration::from_secs(secs)) {
        Ok(Ok(())) => {}
        Ok(Err(p)) => std::panic::resume_unwind(p),
        Err(_) => panic!("still running after {secs}s (the hang this test guards against):\n{src}"),
    }
}

/// `phg run` (VM + JIT) must print exactly what the tree-walker oracle prints, and that must be
/// `want` (an `Ok` stdout) or contain `want` (an `Err` fault).
fn agree(src: &str, want: Result<&str, &str>) {
    let oracle = crate::cli::cmd_treewalk(src);
    match (&oracle, want) {
        (Ok(out), Ok(w)) => assert_eq!(out.trim_end(), w, "oracle output changed:\n{src}"),
        (Err(e), Err(w)) => assert!(e.contains(w), "oracle fault changed: {e}\n{src}"),
        _ => panic!("oracle gave {oracle:?}, the test expects {want:?}:\n{src}"),
    }
    let jit = crate::cli::cmd_run(src);
    assert_eq!(jit, oracle, "JIT (`phg run`) must match the oracle:\n{src}");
}

/// [`agree`], and the JIT must COMPILE the graph rooted at `root` and run native code: a program the
/// JIT declines agrees trivially, and a hit alone is no proof (a callee can compile as its own root
/// while the caller's graph is declined), so the root's whole-graph compile is asserted too.
fn agree_jitted(src: &str, root: &str, want: Result<&str, &str>) {
    agree(src, want);
    let program = super::compile_source(src);
    if let Err(e) =
        crate::jit::Compiled::compile_unboxed(&program, super::func_index(&program, root))
    {
        panic!("the JIT must compile the graph rooted at `{root}`, got {e:?}:\n{src}");
    }
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let _ = crate::vm::Vm::new(&program).with_jit(cache.clone()).run();
    assert!(
        cache.borrow().hits > 0,
        "the JIT must compile and run this shape:\n{src}"
    );
}

const SPIN: &str = "mutable int k = 0; while (k < 3) { k = k + 1; }";

/// JIT-MOD-BAND-SLOT-REUSE: the `x % 2^m` → `band` proof read slot 1's entry-prefix initializer
/// (`a = 0`), but `b` reuses slot 1 by a bare push after `a`'s block dies.
#[test]
fn rem_by_pow2_on_a_reused_slot_keeps_the_sign() {
    let body = "function f(int n): int {\n\
                  { int a = 0; mutable int k = 0; while (k < n) { k = k + 1; } }\n\
                  int b = n - 10;\n\
                  return b % 4;\n\
                }";
    agree(&program(body, "f(3)"), Ok("-3"));
}

/// JIT-NEG-FLOAT-AS-INT: `Op::Neg` is shared by int and float; the JIT typed every operand int.
#[test]
fn negating_a_float_param_is_float_negation() {
    let body = format!("function neg(float x): float {{ {SPIN} return -x; }}");
    agree(&program(&body, "neg(2.5)"), Ok("-2.5"));
}

#[test]
fn negating_a_float_local_does_not_panic() {
    let body = format!("function neg(float x): float {{ {SPIN} float y = x * 1.0; return -y; }}");
    agree_jitted(&program(&body, "neg(2.5)"), "neg", Ok("-2.5"));
}

/// The fix keeps `-x` on a declared-`int` param proven `Int` (`Function::param_scalars`), so a root
/// like `abs` still compiles.
#[test]
fn negating_a_declared_int_param_still_compiles() {
    let body =
        format!("function abs(int x): int {{ {SPIN} if (x < 0) {{ return -x; }} return x; }}");
    agree_jitted(&program(&body, "abs(-7)"), "abs", Ok("7"));
}

/// The same for a declared-`float` param: `-x` is the root's only use of `x`, so nothing else proves
/// it `Float`; without the declaration the root was declined (found by the generated differential).
#[test]
fn negating_a_declared_float_param_still_compiles() {
    let body = format!("function flip(float x): float {{ {SPIN} return -x; }}");
    agree_jitted(&program(&body, "flip(2.5)"), "flip", Ok("-2.5"));
}

#[test]
fn negating_a_loop_carried_float_does_not_panic() {
    let body = "function g(float x): float {\n\
                  mutable float acc = 0.5; mutable int k = 0;\n\
                  while (k < 3) { acc = acc * x; k = k + 1; }\n\
                  return -acc;\n\
                }";
    agree_jitted(&program(body, "g(2.0)"), "g", Ok("-4"));
}

/// JIT-FIXPOINT-PLACEHOLDER-INT: round 1 recorded `g`'s placeholder `Int` return as `h`'s argument
/// kind, round 2 the real `Float`, and the join built a union param the checker never typed.
#[test]
fn a_float_call_result_passed_on_is_not_a_union() {
    let body = "function g(float x): float { return x * 2.5; }\n\
                function h(float z): float { return z * 1.5; }\n\
                function f(float y, int n): float { mutable int i = 0; while (i < n) { i = i + 1; } return h(g(y)); }";
    agree_jitted(&program(body, "f(1.25, 3)"), "f", Ok("4.6875"));
}

/// The backstop behind the provisional sig: `g` returns `k(x)`, so `g`'s round-0 return is recorded as
/// the placeholder `Int` and its callers' later reads are not flagged. `h` then meets `Int` and `Float`
/// at a param the checker never made a union; the fixpoint declines instead of building one.
#[test]
fn a_return_derived_from_a_placeholder_is_declined_not_unioned() {
    let body = "function k(float x): float { return x * 2.5; }\n\
                function g(float x): float { return k(x); }\n\
                function h(float z): float { return z * 1.5; }\n\
                function f(float y, int n): float { mutable int i = 0; while (i < n) { i = i + 1; } return h(g(y)); }";
    agree(&program(body, "f(1.25, 3)"), Ok("4.6875"));
}

/// The same graph's last defect: a float call RESULT passed straight into another call went as a raw
/// `f64` where the ABI word is `i64`; the verifier refused the function, so the whole graph declined.
/// (A function mixing float arithmetic with calls is outside the v1 float subset and declines by
/// design, so the float here is a call result, not arithmetic.)
#[test]
fn a_float_call_result_crosses_the_next_call_as_bits() {
    let body = "function g(float x): float { return x * 2.5; }\n\
                function f(float y, int n): float { mutable int i = 0; while (i < n) { i = i + 1; } return g(g(y)); }";
    agree_jitted(&program(body, "f(1.25, 3)"), "f", Ok("7.8125"));
}

/// JIT-FAULT-EXIT-OPLIST: two emit arms branch to the fault-exit block that a hand-kept op list
/// never asked for: a map write on a moved param, and returning a borrowed string param.
#[test]
fn a_map_write_on_a_param_in_a_jit_callee_does_not_panic() {
    let body = "function put(Map<string, int> m): int { mutable Map<string, int> w = m; w[\"k\"] = 5; return 1; }\n\
                function f(int n): int {\n\
                  mutable int i = 0; mutable int s = 0;\n\
                  while (i < n) { s = s + put([\"a\" => i]); i = i + 1; }\n\
                  return s;\n\
                }";
    agree(&program(body, "f(4)"), Ok("4"));
}

#[test]
fn returning_a_borrowed_string_param_does_not_panic() {
    let body = "function pick(string s, int k): string { if (k > 0) { return s; } return s; }\n\
                function f(int n): int {\n\
                  mutable int i = 0; mutable int t = 0;\n\
                  while (i < n) { t = t + String.length(pick(\"ab\", i)); i = i + 1; }\n\
                  return t;\n\
                }";
    agree(&program(body, "f(3)"), Ok("6"));
}

/// JIT-ENUM-PAYLOAD-AS-INT: a bare param feeding an enum payload was proven `Int` whatever the
/// payload's declared type.
fn enum_payload(decl: &str, ty: &str, ctor: &str, other: &str, call: &str, want: &str) {
    let body = format!(
        "{decl}\n\
         function unwrap({ty} r, int n): {ty} {{\n\
           mutable int i = 0; while (i < n) {{ i = i + 1; }}\n\
           var s = new {ctor}(r);\n\
           return match (s) {{ {ctor}(x) => x, {other}() => r }};\n\
         }}"
    );
    agree(&program(&body, call), Ok(want));
}

/// A declared-`int` param feeding an `int` payload is still proven `Int` (`Function::param_scalars`),
/// so the common shape keeps compiling.
#[test]
fn an_int_enum_payload_from_a_declared_int_param_still_compiles() {
    let body = "enum Opt { Some(int v), None }\n\
                function wrap(int r, int n): int {\n\
                  mutable int i = 0; while (i < n) { i = i + 1; }\n\
                  var s = new Some(r);\n\
                  return match (s) { Some(x) => x + 1, None() => r };\n\
                }";
    agree_jitted(&program(body, "wrap(41, 3)"), "wrap", Ok("42"));
}

#[test]
fn a_float_enum_payload_keeps_its_value() {
    enum_payload(
        "enum Shape { Circle(float r), Dot }",
        "float",
        "Circle",
        "Dot",
        "unwrap(2.5, 3)",
        "2.5",
    );
}

#[test]
fn a_bool_enum_payload_keeps_its_value() {
    enum_payload(
        "enum Flag { On(bool v), Off }",
        "bool",
        "On",
        "Off",
        "unwrap(true, 3)",
        "true",
    );
}

#[test]
fn a_string_enum_payload_keeps_its_value() {
    enum_payload(
        "enum Tag { Named(string v), Anon }",
        "string",
        "Named",
        "Anon",
        "unwrap(\"hey\", 3)",
        "hey",
    );
}

/// JIT-CALL-BEFORE-STICKY-CHECK: a speculated (wrapped) overflow was passed to a JIT callee before
/// the caller's sticky flag was checked; the callee then looped ~4.6e18 times where the VM faults.
#[test]
fn an_overflowed_argument_faults_before_the_call() {
    let body = "function spin(int n): int { mutable int i = n; mutable int c = 0; while (i > 0) { i = i - 1; c = c + 1; } return c; }\n\
                function scale(int x): int { mutable int k = 0; while (k < 1) { k = k + 1; } return spin(x * 4611686018427387904); }";
    agree_within(
        60,
        program(body, "scale(5)"),
        Err(crate::value::FAULT_INT_OVERFLOW),
    );
}

/// JIT-RANGEACC-GUARD-ANY-CMP: the outer-loop accumulator elision accepted any comparison in the
/// guard, so an unbounded `>=` / `>` / `!=` loop lost its overflow checks and never faulted.
#[test]
fn an_unbounded_outer_guard_keeps_the_accumulator_checked() {
    for guard in ["i >= 1", "i > 0", "i != 0"] {
        let body = format!(
            "function f(): int {{ mutable int acc = 0; mutable int i = 1; while ({guard}) {{ acc = acc + 2305843009213693952; i = i + 1; }} return acc; }}"
        );
        agree_within(
            60,
            program(&body, "f()"),
            Err(crate::value::FAULT_INT_OVERFLOW),
        );
    }
}

/// JIT-STRCONST-SLOT-PANIC: more short string constants in one graph than the handle arena has slots
/// indexed past its end. A graph with more than an eighth of the slots is not compiled.
#[test]
fn many_short_string_constants_do_not_overrun_the_arena() {
    let mut body = String::from("function f(int n): int { mutable int t = 0; mutable int k = 0; while (k < n) { k = k + 1; }\n");
    for i in 0..4200 {
        body.push_str(&format!("t = t + String.length(\"s{i}\");\n"));
    }
    body.push_str("return t; }");
    let src = program(&body, "f(1)");
    agree(&src, Ok("19890"));
    let program = super::compile_source(&src);
    let entry = super::func_index(&program, "f");
    let refused = crate::jit::Compiled::compile_unboxed(&program, entry).err();
    assert!(
        format!("{refused:?}").contains("4200 short string constants"),
        "{refused:?}"
    );
}

/// JIT-FLOAT-ARITH-UNKNOWN-OPERAND (found by the generated differential, DEC-646): float arithmetic
/// pushed `Float` whatever its operands were, and the emit ran `fmul` on the raw values. A float param
/// left unproven (`Unknown`, an I64 value) made an I64 `fmul` that `ub_push` stored into an F64
/// variable: Cranelift panicked and `phg run` exited 101. Here `p0`'s proof was lost at the native
/// call (the pre-pass cleared its stack on any op it did not model); the fix models the call, so the
/// root compiles.
#[test]
fn a_float_param_times_a_converted_int_compiles() {
    let body = "function f(float p0): float { return p0 * (9 as float); }";
    let src = format!("{HEAD}{body}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{f(1.5)}} {{f(1.5)}} {{f(1.5)}}\"); }}");
    agree_jitted(&src, "f", Ok("13.5 13.5 13.5"));
}

/// The same defect where the proof is lost at a `match`'s jumps (still unproven after the fix): the
/// float arithmetic now declines an operand that is not `Float` instead of miscompiling it.
#[test]
fn float_arithmetic_on_an_unproven_operand_falls_back() {
    let body = "enum EI { I(int v), IN }\n\
                function f(float p0): float { return p0 * match (new I(1)) { I(x) => 2.0, IN() => 3.0 }; }";
    let src = format!("{HEAD}{body}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{f(1.5)}} {{f(1.5)}} {{f(1.5)}}\"); }}");
    agree(&src, Ok("3 3 3"));
}

/// What each copy may borrow from was worked out again for every copy alive at every call: a cube, so this
/// 100 KB program ran for hours before its first line. Past a bound the function stays on the VM.
#[test]
fn a_long_chain_of_copies_is_judged_in_time() {
    let chain = |n: usize| {
        let link = |i: usize| format!("string v{i} = v{}; k = k + g(v{i}); ", i - 1);
        let links: String = (1..n).map(link).collect();
        let f = format!(
            "function g(string s): int {{ return String.length(s); }}\n\
             function f(int n): int {{ mutable int k = 0; mutable string a = \"a\" + \"b\"; \
             for (int i in 0..n) {{ string v0 = a; {links} }} return k; }}"
        );
        program(&f, "f(1)")
    };
    agree_jitted(&chain(100), "f", Ok("198"));
    agree_within(120, chain(3_000), Ok("5998"));
    // Past what the check keeps, the function is declined by name: a check cut short proves nothing.
    let link = |i: usize| {
        let (a, b) = (i - 1, i.saturating_sub(2));
        format!("string v{i} = if (k > {i}) {{ v{a} }} else {{ v{b} }}; k = k + g(v{i}); ")
    };
    let links: String = (1..1_300).map(link).collect();
    let f = format!(
        "function g(string s): int {{ return String.length(s); }}\n\
         function f(int n): int {{ mutable int k = 0; mutable string a = \"a\" + \"b\"; \
         for (int i in 0..n) {{ string v0 = a; {links} }} return k; }}"
    );
    let program = super::compile_source(&program(&f, "f(1)"));
    let judged = crate::jit::Compiled::compile_unboxed(&program, super::func_index(&program, "f"));
    let why = format!("{:?}", judged.err());
    assert!(why.contains("too many copies to follow"), "{why}");
}
