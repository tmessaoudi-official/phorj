//! A `null` beside what native code took on later: parameters that are lists, maps or unions, lists of optional
//! values, object fields, and loops. Native code holds no `null`, so each of them must run on the VM or be refused.

use super::null_tests::agreed;

/// Calls with and without the `null`, in turn, often enough for both to be tried natively.
fn in_turn(functions: &str, call: &str) -> (String, usize) {
    agreed(
        functions,
        &format!(
            "mutable int t = 0; mutable int i = 0; while (i < 60) {{ t = t + {call}; i = i + 1; }} \
             Output.printLine(\"{{t}}\");"
        ),
    )
}

#[test]
fn a_null_beside_a_list_or_a_map() {
    let (out, hits) = agreed(
        "function f(List<int> xs, int? n): int { return xs[1] + (n ?? 100); } \
         function work(int n): int { List<int> xs = [1, 2]; mutable int t = 0; mutable int i = 0; \
           while (i < n) { t = t + f(xs, i); i = i + 1; } return t; }",
        "List<int> xs = [1, 2]; int? none = null; Output.printLine(\"{work(60)} {f(xs, none)} {work(60)}\");",
    );
    assert_eq!(out, "1890 102 1890");
    assert!(hits > 0, "work must run natively");
    let (out, _) = agreed(
        "function f(Map<string, int> m, int? n): int { return m[\"b\"] + (n ?? 100); }",
        "Map<string, int> m = [\"a\" => 1, \"b\" => 2]; int? none = null; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + f(m, i) + f(m, none); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "8010");
}

/// A list or a map that may be `null` is the VM's for now; this holds what the three engines print.
#[test]
fn a_list_or_a_map_that_may_be_null() {
    let (out, _) = agreed(
        "function f(List<int>? xs): int { if (var x = xs) { return x[0] + x[1]; } return 1000; }",
        "List<int> xs = [1, 2]; List<int>? none = null; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + f(xs) + f(none); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "60180");
    let (out, _) = agreed(
        "function f(Map<string, int>? m): int { if (m is null) { return 1000; } return 3; }",
        "Map<string, int> m = [\"a\" => 1]; Map<string, int>? none = null; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + f(m) + f(none); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "60180");
}

/// A call with `null` is the VM's from the start: it is never handed to native code, which runs the others.
#[test]
fn a_call_with_null_does_not_start_native_code() {
    let functions = "function f(int? n): int { return (n ?? 100) + 1; }";
    let main = "int? none = null; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + f(i); try { t = t + f(none); } catch (Error e) { t = 0; } i = i + 1; } Output.printLine(\"{t}\");";
    let (out, cache, _) = super::hot_loops::engines(&super::hot_loops::program(
        &["Runtime.Error"],
        functions,
        main,
    ));
    assert_eq!(out.as_deref(), Ok("7890\n"));
    assert_eq!(
        (cache.nulls.iter().sum::<u64>(), cache.redos),
        (60, 0),
        "calls with null, calls given back"
    );
    assert!(cache.hits > 50, "{} native calls", cache.hits);
}

/// The `null` is inside the list, where no look at the arguments finds it.
#[test]
fn a_list_of_values_that_may_be_null() {
    let (out, _) = agreed(
        "function f(List<int?> xs, int i): int { return xs[i % 3] ?? 50; } \
         function sum(List<int?> xs): int { mutable int t = 0; for (int? x in xs) { t = t + (x ?? 7); } return t; }",
        "List<int?> xs = [1, null, 3]; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + f(xs, i) * 100 + sum(xs); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "108660");
    let (out, _) = agreed(
        "function f(int k): int { List<int?> xs = [k, null]; return (xs[k % 2] ?? 5) + (xs[0] ?? 9); }",
        "mutable int t = 0; mutable int i = 0; while (i < 10) { t = t + f(i); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "90");
}

/// `0` is the word native code would hold for a `null`.
#[test]
fn two_values_that_may_be_null_compared() {
    let (out, _) = in_turn(
        "function same(int? a, int? b): bool { return a == b; } \
         function f(int i): int { int? none = null; if (same(none, 0)) { return 1000; } if (same(i, i)) { return 1; } return 0; }",
        "f(i)",
    );
    assert_eq!(out, "60");
    let (out, _) = agreed(
        "function same(int? a, int? b): bool { return a == b; }",
        "int? none = null; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { if (same(none, 0)) { t = t + 1000; } if (same(i, 5)) { t = t + 1; } if (same(i, none)) { t = t + 1000; } if (same(none, none)) { t = t + 2; } i = i + 1; } \
         Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "121");
}

#[test]
fn a_union_that_may_be_null() {
    let (out, _) = agreed(
        "function f(int|string|null v): int { if (v is null) { return 1000; } if (v instanceof int) { return v; } return 5; }",
        "mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + f(i) + f(\"text {i}\") + f(null); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "62070");
}

#[test]
fn a_field_that_may_be_null() {
    let (out, _) = agreed(
        "class Box { constructor(public int? n) {} } \
         function read(Box b): int { return b.n ?? 100; } \
         function made(int i): int { Box b = new Box(i); return (b.n ?? 100) + read(b); }",
        "Box none = new Box(null); Box some = new Box(4); mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + read(none) + read(some) + made(1); i = i + 1; } Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "6360");
}

/// The value becomes `null` in the middle of a loop, which is the VM's; or a loop is entered while it is one.
#[test]
fn a_local_that_becomes_null_in_a_loop() {
    let (out, _) = agreed(
        "",
        "mutable int? n = 3; mutable int t = 0; mutable int i = 0; \
         while (i < 9000) { t = t + (n ?? 1); if (i == 5000) { n = null; } if (i == 7000) { n = 2; } i = i + 1; } \
         Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "21001");
    let (out, _) = agreed(
        "function f(int? n, int times): int { mutable int t = 0; mutable int i = 0; \
           while (i < times) { if (var x = n) { t = t + x; } else { t = t + 1000; } i = i + 1; } return t; }",
        "Output.printLine(\"{f(null, 9000)} {f(2, 9000)}\");",
    );
    assert_eq!(out, "9000000 18000");
}

#[test]
fn a_null_a_function_value_took_along() {
    let (out, _) = agreed(
        "function twice((int) => int g, int k): int { return g(k) + g(k); }",
        "int? none = null; int? some = 4; mutable int t = 0; mutable int i = 0; \
         while (i < 60) { t = t + twice(function(int k) => k + (none ?? 10), i) + twice(function(int k) => k + (some ?? 10), i); i = i + 1; } \
         Output.printLine(\"{t}\");",
    );
    assert_eq!(out, "8760");
}
