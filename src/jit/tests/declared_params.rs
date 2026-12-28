//! What a parameter's declaration alone tells the unboxed compiler (`Function::param_scalars`): `int` and
//! `float` need no arithmetic in the body to be known.

use super::hot_loops::{engines, program};
use super::*;

/// A parameter declared `int` or `float` is one, whatever the body does with it: a number that only goes
/// into a list, a map or a text kept the whole function on the VM.
#[test]
fn a_declared_number_needs_no_arithmetic() {
    for (what, body, want) in [
        ("a list", "List<int> xs = [n, 2]; return xs[0];", "6\n"),
        (
            "a map",
            "Map<string, int> m = [\"a\" => n]; return m[\"a\"];",
            "6\n",
        ),
        (
            "a text",
            "string s = \"n is {n}\"; return String.length(s);",
            "24\n",
        ),
        ("a float", "if (x < 1.0) { return 1; } return 2;", "6\n"),
    ] {
        let functions = format!("function f(int n, float x): int {{ {body} }}");
        let main = "discard String.length(\"\"); mutable int t = 0; for (int i in 0..4) { t = t + f(i, i * 0.75); } Output.printLine(\"{t}\");";
        let src = program(
            &["String"],
            &functions,
            &main.replace("i * 0.75", "0.75 * [0.0, 1.0, 2.0, 3.0][i]"),
        );
        let (out, cache, _) = engines(&src);
        assert_eq!(out.as_deref(), Ok(want), "{what}");
        assert!(
            cache.hits > 0 && cache.redos == 0,
            "{what}: {} calls ran natively",
            cache.hits
        );
    }
}

#[test]
fn unboxed_float_comparison_is_the_vms() {
    // Two params DECLARED `float` are compared as floats, never `icmp`'d on their bits: a NaN is unequal to
    // all and ordered with none, and the two zeros are equal.
    let ops = [
        ("eq", "=="),
        ("ne", "!="),
        ("lt", "<"),
        ("gt", ">"),
        ("le", "<="),
        ("ge", ">="),
    ];
    let functions: String = ops
        .iter()
        .map(|(name, op)| format!("function {name}(float a, float b): int {{ if (a {op} b) {{ return 1; }} return 0; }}\n"))
        .collect();
    let program = compile_source(&format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n{functions}\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{}}"
    ));
    let values = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -0.0,
        1.5,
        -1.5,
        f64::MIN_POSITIVE,
    ];
    for (name, _) in ops {
        let f = func_index(&program, name);
        let compiled = Compiled::compile_unboxed(&program, f).expect("eligible");
        for a in values {
            for b in values {
                let args = [Value::Float(a), Value::Float(b)];
                let JitRun::Value(jit) = compiled.run_unboxed(&args, 1) else {
                    panic!("{name}({a}, {b}) went back to the VM");
                };
                let vm = vm_int(&program, f, args.to_vec());
                assert_eq!(as_int(&jit), vm, "{name}({a}, {b})");
            }
        }
    }
}

#[test]
fn a_declared_int_is_returned_as_it_came() {
    let program = compile_source(&program(
        &[],
        "function identity(int n): int { return n; }",
        "",
    ));
    let f = func_index(&program, "identity");
    let compiled = Compiled::compile_unboxed(&program, f).expect("a declared int is an int");
    let JitRun::Value(v) = compiled.run_unboxed(&[Value::Int(-7)], 1) else {
        panic!("identity(-7) went back to the VM");
    };
    assert_eq!(as_int(&v), -7);
}

/// Two values of a type parameter are compared as what they are. One graph can hold calls that pass ints and
/// calls that pass floats, bools or strings: the parameter then has no kind (JIT-UNKNOWN-ARGUMENT-TYPED).
#[test]
fn a_type_parameter_is_never_typed_after_another_call() {
    const SAME: &str = "function same<T>(T a, T b): int { if (a == b) { return 1; } return 0; }\n";
    const BODY: &str = "{ mutable int t = 0; mutable int i = 0; while (i < n) { t = t + CALL; i = i + 1; } return t; }";
    let mid = |call: &str| {
        let body = BODY.replace("CALL", call);
        format!("function mid<T>(T a, T b, int n): int {body}")
    };
    let work = |call: &str| {
        let body = BODY.replace("CALL", call);
        format!("function work(float f, float g, int n): int {body}")
    };
    for (what, function, call, want) in [
        ("floats and ints", work("same(f, g) + same(i, i)"), "work(0.0, -0.0, 9000)", "18000\n"),
        ("the entry has the type parameter", mid("same(a, b) + same(i, i)"), "mid(0.0, -0.0, 9000)", "18000\n"),
        ("a bool beside them", mid("same(a, b) + same(i < 5, true)"), "mid(0.0, -0.0, 9000)", "9005\n"),
        ("strings beside an int as big as a handle", mid("same(a, b) + same(\"abc\", \"abd\")"),
            "mid(4611686018427387909, 4611686018427387910, 9000)", "0\n"),
        ("texts for the entry", mid("same(a, b) + same(i, i)"), "mid(\"abc\", \"abd\", 9000)", "9000\n"),
        ("through another function", format!("function pick<T>(T a, T b, bool q): T {{ if (q) {{ return a; }} return b; }}\n{}",
            mid("same(pick(a, b, true), b) + same(pick(i, 3, true), i)")), "mid(0.0, -0.0, 9000)", "18000\n"),
        ("a call of itself with ints", "function mid<T>(T a, T b, int n): int { if (n == 0) { return same(a, b); } return mid(1, 2, 0) + same(a, b); }".to_string(),
            "mid(0.0, -0.0, 5)", "1\n"),
        ("a function value", format!("function work(float f, float g, int n): int {{ var eq = function(float a, float b): int => same(a, b); {}",
            BODY.replace("CALL", "eq(f, g) + same(i, i)").trim_start_matches('{')), "work(0.0, -0.0, 9000)", "18000\n"),
    ] {
        let main = format!("Output.printLine(\"{{{call}}}\");");
        let (out, _, _) = engines(&program(&[], &format!("{SAME}{function}"), &main));
        assert_eq!(out.as_deref(), Ok(want), "{what}");
    }
}

/// A type parameter whose kind does not matter costs nothing: the graph stays native.
#[test]
fn a_mixed_type_parameter_nothing_reads_stays_native() {
    let functions = "function after<T>(T x, int n): int { return n % 7 + 1; }\n\
        function work(float f, bool b, int n): int { mutable int t = 0; mutable int i = 0; \
          while (i < n) { t = t + after(f, i) + after(i, i) + after(b, 1); i = i + 1; } return t; }";
    let main = "Output.printLine(\"{work(0.5, true, 9000)}\");";
    let whole = compile_source(&program(&[], functions, main));
    let work = func_index(&whole, "work");
    Compiled::compile_unboxed(&whole, work).expect("the caller and all it calls");
    let (out, cache, _) = engines(&program(&[], functions, main));
    assert_eq!(out.as_deref(), Ok("89990\n"));
    assert!(
        cache.hits > 0 && cache.redos == 0,
        "{} calls ran natively",
        cache.hits
    );
}

/// A string or a list has an owner, and a parameter that takes ints and bools too frees nothing: in whatever
/// order the calls stand, the function is left to the VM. Native code kept each round's word to its end.
#[test]
fn a_string_or_a_list_never_reaches_a_mixed_parameter() {
    let made = "String.repeat(\"0123456789é\", 4 + i % 2)";
    for (given, third) in [
        ("a string", "s"),
        ("a made string", made),
        ("a list", "xs"),
        ("a map", "m"),
    ] {
        let calls = ["after(i, i)", "after(b, i)", &format!("after({third}, i)")];
        for order in [[0, 1, 2], [2, 0, 1], [0, 2, 1]] {
            let sum = order.map(|k| calls[k]).join(" + ");
            let functions = format!(
                "function after<T>(T x, int n): int {{ return n % 7 + 1; }}\n\
                 function work(string s, List<int> xs, Map<string, int> m, bool b, int n): int {{ \
                   mutable int t = String.length(s) + List.length(xs) + Map.size(m); mutable int i = 0; \
                   while (i < n) {{ t = t + {sum}; i = i + 1; }} return t; }}"
            );
            let main = "string s = String.repeat(\"0123456789é\", 5); List<int> xs = [1, 2, 3]; \
                        Map<string, int> m = [\"a\" => 1]; Output.printLine(\"{work(s, xs, m, true, 9000)}\");";
            take_most_held();
            let (out, _, _) = engines(&program(&["List", "Map", "String"], &functions, main));
            assert_eq!(out.as_deref(), Ok("108044\n"), "{given}, {order:?}");
            let held = take_most_held();
            assert!(
                held <= 6,
                "{given}, {order:?}: a loop ended with {held} values held"
            );
        }
    }
}

/// A `bool` parameter and a lambda's parameters are typed by their declarations too.
#[test]
fn a_declared_bool_and_a_lambda_parameter_have_their_kinds() {
    let program = compile_source(&program(
        &[],
        "function flag(bool b): bool { return b; }",
        "",
    ));
    let f = func_index(&program, "flag");
    let compiled = Compiled::compile_unboxed(&program, f).expect("a declared bool is a bool");
    for b in [true, false] {
        let JitRun::Value(v) = compiled.run_unboxed(&[Value::Bool(b)], 1) else {
            panic!("flag({b}) went back to the VM");
        };
        assert!(matches!(v, Value::Bool(got) if got == b));
    }
    // A lambda's captures come first and have none.
    let program = compile_source(&super::hot_loops::program(
        &[],
        "function work(float f): bool { var under = function(float x, float y): bool => x < y; return under(f, 1.0); }",
        "",
    ));
    let lambda = program
        .functions
        .iter()
        .position(|f| f.name.starts_with("<lambda"));
    let f = lambda.expect("the lambda is a function of the program");
    let compiled = Compiled::compile_unboxed(&program, f).expect("its parameters are floats");
    let JitRun::Value(v) = compiled.run_unboxed(&[Value::Float(-0.0), Value::Float(0.0)], 1) else {
        panic!("the lambda went back to the VM");
    };
    assert!(matches!(v, Value::Bool(false)), "-0.0 is not below 0.0");
}

/// A value whose kind nothing shows is compared with nothing: a missing one is not `0` nor `false`, an object
/// is not `0`, and a string of a union is not a number (JIT-UNKNOWN-ARGUMENT-TYPED).
#[test]
fn a_value_of_unknown_kind_is_never_taken_for_the_other_side_s() {
    const SAME: &str = "function same<T>(T a, T b): bool { return a == b; }\n\
        class Foo { constructor(public int n) {} }\n";
    for (what, function, call, want) in [
        ("null and a local copy of an int", "function f(int? x, int k): bool { int? z = k; return x == z; }", "f(null, 0)", 0),
        ("null and an int, generic", "function f(int? x, int k): bool { return same(x, k); }", "f(null, 0)", 0),
        ("null and a literal, generic", "function f(int? x): bool { return same(x, 0); }", "f(null)", 0),
        ("null and a bool", "function f(bool? x, bool k): bool { bool? z = k; return x == z; }", "f(null, false)", 0),
        ("two optionals", "function g(int? a, int? b): bool { return a == b; } function f(int? x): bool { return g(x, 0); }", "f(null)", 0),
        ("not equal", "function g(int? a, int? b): bool { return a != b; } function f(int? x): bool { return g(x, 0); }", "f(null)", 9000),
        ("an object", "function f(Foo|int x): bool { return same(x, 0); }", "f(new Foo(3))", 0),
        ("a float of a union", "function f(int|float|null x): bool { return same(x, 0); }", "f(0.0)", 0),
        ("a string of a union", "function f(int|string|null x, int i): bool { return same(x, i % 3); }", "f(\"abc\", i)", 0),
        ("no call", "function f(int? x): bool { int? z = 0; return x == z; }", "f(null)", 0),
        ("one that is there", "function f(int? x, int k): bool { int? z = k; return x == z; }", "f(0, 0)", 9000),
    ] {
        let main = format!(
            "mutable int t = 0; for (int i in 0..9000) {{ if ({call}) {{ t = t + 1; }} }} Output.printLine(\"{{t}}\");"
        );
        let (out, _, _) = engines(&program(&[], &format!("{SAME}{function}"), &main));
        assert_eq!(out, Ok(format!("{want}\n")), "{what}");
    }
}

/// A lambda's parameter is typed by all that call it: a list native, the program itself, or both. One that
/// also gets `null` or a float has no kind, whatever the list holds.
#[test]
fn a_lambda_parameter_is_typed_by_every_call_of_it() {
    let same = "var f = function(int? x): int { int? z = 0; if (x == z) { return 1; } return 2; };";
    let float = "var f = function(int|float x): int { int|float z = 0; if (x == z) { return 1; } return 2; };";
    for (what, function, calls, want) in [
        ("maxBy, then null", format!("function g(int? y): int {{ {same} List<int?> xs = [1, 2, 3]; int? m = List.maxBy(xs, f) ?? 0; return f(y); }}"),
            ["g(null)", "g(0)", "g(7)"], "18000 9000 18000\n"),
        ("minBy, then a float", format!("function g(float y): int {{ {float} List<int|float> xs = [1, 2, 3]; var m = List.minBy(xs, f) ?? 0; return f(y); }}"),
            ["g(0.0)", "g(-0.0)", "g(7.5)"], "18000 18000 18000\n"),
        ("sumBy, then null", format!("function g(int? y): int {{ {same} List<int?> xs = [0, 2]; return List.sumBy(xs, f) * 10 + f(y); }}"),
            ["g(null)", "g(0)", "g(7)"], "288000 279000 288000\n"),
        ("called with an int, then null", format!("function g(int? y): int {{ {same} return f(0) * 10 + f(y); }}"),
            ["g(null)", "g(0)", "g(7)"], "108000 99000 108000\n"),
    ] {
        let main = calls.map(|c| format!("mutable int t = 0; for (int i in 0..9000) {{ t = t + {c}; }} Output.print(\"{{t}}\");"));
        let main = format!(
            "{{ {} }} Output.print(\" \"); {{ {} }} Output.print(\" \"); {{ {} }} Output.printLine(\"\");",
            main[0], main[1], main[2]
        );
        let (out, _, _) = engines(&program(&["List"], &function, &main));
        assert_eq!(out.as_deref(), Ok(want), "{what}");
    }
}

/// What a lambda captures is an int here, so comparing it needs no arithmetic in the body.
#[test]
fn a_captured_int_is_compared_natively() {
    for (what, call, want) in [
        ("count", "List.count(xs, function(int x): bool => x % 3 == r)", "18000\n"),
        ("count, an order", "List.count(xs, function(int x): bool => x > r)", "40500\n"),
        (
            "filter",
            "List.length(List.filter(xs, function(int x): bool => x == r))",
            "9000\n",
        ),
        (
            "sumBy",
            "List.sumBy(xs, function(int x): int { if (x > r) { return 1; } return 0; })",
            "40500\n",
        ),
        (
            "reduce",
            "List.reduce(xs, 0, function(int a, int x): int { if (x > r) { return a + 1; } return a; })",
            "40500\n",
        ),
        ("a map", "Map.size(Map.filter(m, function(int v): bool => v > r))", "13500\n"),
    ] {
        let functions = format!(
            "function work(int r): int {{ List<int> xs = [0, 1, 2, 3, 4, 5]; Map<string, int> m = [\"a\" => 1, \"b\" => 5]; return {call}; }}"
        );
        let main = "mutable int t = 0; for (int i in 0..9000) { t = t + work(i % 2); } Output.printLine(\"{t}\");";
        let src = program(&["List", "Map"], &functions, main);
        let whole = compile_source(&src);
        let work = func_index(&whole, "work");
        if let Err(e) = Compiled::compile_unboxed(&whole, work) {
            panic!("{what}: {e:?}");
        }
        let (out, _, _) = engines(&src);
        assert_eq!(out.as_deref(), Ok(want), "{what}");
    }
}
