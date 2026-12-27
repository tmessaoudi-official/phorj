//! A constant map or list took its whole function off the JIT (PERF-COLLECTION-CONST-JIT). One keyed by
//! ints, bools or strings is a table compiled code reads by address; a key it has not makes the VM raise the fault.

use super::*;

/// The function `f` of `T`, whose constants are `consts`, compiled: `Err` = the VM runs it.
fn built(consts: &str, f: &str) -> (BytecodeProgram, usize, Result<Compiled, JitError>) {
    let program = compile_source(&format!(
        "package Main; import Core.Output; import Core.Map; import Core.Runtime.Entry; \
         import Core.Runtime.EntryKind; class T {{ {consts} }} {f} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{}}"
    ));
    let at = func_index(&program, "f");
    let compiled = Compiled::compile_unboxed(&program, at);
    (program, at, compiled)
}

/// `f` answers each argument in native code as on the VM, or both have no answer; how many had one.
fn agreed(consts: &str, f: &str, args: &[Value]) -> usize {
    let (program, at, compiled) = built(consts, f);
    let compiled = compiled.unwrap_or_else(|e| panic!("{consts} {f}: {e:?}"));
    let mut answered = 0;
    // Twice, so that a run cannot have changed what the next one reads.
    for arg in args.iter().chain(args) {
        let vm = crate::vm::Vm::new(&program).run_entry(at, vec![arg.clone()]);
        match (compiled.run_unboxed(std::slice::from_ref(arg), 1), vm) {
            (JitRun::Value(native), Ok((vm, _))) => {
                assert_eq!(format!("{native:?}"), format!("{vm:?}"), "{f} of {arg:?}");
                answered += 1;
            }
            (JitRun::Fault(m), Err(_)) => assert_eq!(m, REDO_ON_VM),
            (native, vm) => panic!("{consts} {f} of {arg:?}: {native:?} and {vm:?}"),
        }
    }
    answered / 2
}

fn ints(keys: impl IntoIterator<Item = i64>) -> Vec<Value> {
    keys.into_iter().map(Value::Int).collect()
}

#[test]
fn a_map_of_neighbouring_keys_is_read_natively() {
    let f = "function f(int k): int { return T.M[k]; }";
    let edges = [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX];
    let zero = "public const Map<int, int> M = [0 => 3, 1 => 5, 2 => 7, 3 => 11];";
    assert_eq!(agreed(zero, f, &ints((-3..8).chain(edges))), 4);
    let shifted = "public const Map<int, int> M = [-1 => 9, -2 => 8, 1 => 11, 0 => -10];";
    assert_eq!(agreed(shifted, f, &ints((-5..5).chain(edges))), 4);
    let one = "public const Map<int, int> M = [7 => 1];";
    assert_eq!(agreed(one, f, &ints((5..10).chain(edges))), 1);
    let last =
        "public const Map<int, int> M = [9223372036854775807 => 1, 9223372036854775806 => 2];";
    assert_eq!(agreed(last, f, &ints((-5..5).chain(edges))), 2);
}

#[test]
fn a_map_with_holes_is_read_natively() {
    let f = "function f(int k): int { return T.M[k]; }";
    let edges = [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX];
    // 0 is the first key a map may lack, so it marks the unused pairs here; then 1, then 2.
    let codes = "public const Map<int, int> M = [200 => 1, 404 => 2, 500 => 3];";
    assert_eq!(agreed(codes, f, &ints((-3..600).chain(edges))), 3);
    let two = "public const Map<int, int> M = [0 => 1, 2 => 2];";
    assert_eq!(agreed(two, f, &ints((-3..9).chain(edges))), 2);
    let far = "public const Map<int, int> M = [0 => 1, 1 => 6, -9223372036854775807 => 2, \
               9223372036854775807 => 3];";
    assert_eq!(agreed(far, f, &ints((-3..9).chain(edges))), 4);
    // Many keys, and neighbours of each that the map has not.
    let keys: Vec<i64> = (0..700).map(|i| i * i * 7919 - 400_000).collect();
    let list: Vec<String> = keys.iter().map(|k| format!("{k} => {}", k / 3)).collect();
    let many = format!("public const Map<int, int> M = [{}];", list.join(", "));
    let around = keys.iter().flat_map(|k| [k - 1, *k, k + 1]).chain(edges);
    let around: std::collections::BTreeSet<i64> = around.chain(-9..9).collect();
    assert_eq!(agreed(&many, f, &ints(around)), 700);
}

#[test]
fn every_kind_of_value_is_read_natively() {
    let keys = ints(-1..9);
    let text = "a text too long to be kept in one slot";
    for (ty, dense, holes) in [
        ("float", "[0 => 0.5, 1 => -0.0]", "[0 => 1.25, 5 => 2.0]"),
        ("bool", "[0 => true, 1 => false]", "[0 => false, 5 => true]"),
        (
            "string",
            "[0 => \"ok\", 1 => \"\"]",
            "[0 => \"é\", 5 => \"LONG\"]",
        ),
    ] {
        for map in [dense, holes] {
            let map = map.replace("LONG", text);
            let consts = format!("public const Map<int, {ty}> M = {map};");
            let f = format!("function f(int k): {ty} {{ return T.M[k]; }}");
            assert_eq!(agreed(&consts, &f, &keys), 2, "{consts}");
        }
    }
    let list = "public const List<float> L = [0.5, 1.5, 2.5];";
    let f = "function f(int k): float { return T.L[k]; }";
    assert_eq!(agreed(list, f, &keys), 3);
}

#[test]
fn a_map_keyed_by_bools_is_read_natively() {
    let both = [Value::Bool(false), Value::Bool(true)];
    let f = "function f(bool k): string { return T.M[k]; }";
    let full = "public const Map<bool, string> M = [true => \"yes\", false => \"no\"];";
    assert_eq!(agreed(full, f, &both), 2);
    let half = "public const Map<bool, string> M = [true => \"yes\"];";
    assert_eq!(agreed(half, f, &both), 1);
}

#[test]
fn whether_a_constant_map_has_a_key_is_answered_natively() {
    let f = "function f(int k): bool { return Map.has(T.M, k); }";
    let keys = ints((-3..9).chain([i64::MIN, i64::MAX]));
    let dense = "public const Map<int, int> M = [1 => 3, 2 => 5];";
    assert_eq!(agreed(dense, f, &keys), keys.len());
    let holes = "public const Map<int, string> M = [1 => \"a\", 7 => \"b\"];";
    assert_eq!(agreed(holes, f, &keys), keys.len());
}

#[test]
fn a_constant_map_held_in_a_variable_is_read_natively() {
    let consts = "public const Map<int, int> M = [0 => 3, 1 => 5]; \
                  public const Map<int, int> N = [0 => 4, 1 => 6];";
    let f = "function f(int k): int { Map<int, int> m = T.M; mutable int s = 0; \
             for (int i in 0..k) { s = s + m[i % 2] * T.N[i % 2]; } return s; }";
    assert_eq!(agreed(consts, f, &ints([0, 1, 2, 7])), 4);
}

#[test]
fn a_changed_copy_of_a_constant_leaves_the_constant_alone() {
    let consts = "public const Map<int, int> M = [0 => 3, 1 => 5];";
    let program = compile_source(&format!(
        "package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind; \
         class T {{ {consts} }} \
         function f(int k): int {{ mutable Map<int, int> m = T.M; m[k] = 100; return m[k] + T.M[0]; }} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
           for (int i in 0..40) {{ Output.printLine(\"{{f(i % 3)}} {{T.M[0]}}\"); }} }}"
    ));
    let native = crate::vm::Vm::new(&program)
        .with_jit(std::rc::Rc::new(std::cell::RefCell::new(
            crate::vm::JitCache::new(),
        )))
        .run()
        .expect("jit run");
    let vm = crate::vm::Vm::new(&program).run().expect("vm run");
    assert_eq!(native, vm);
    assert_eq!(native.lines().next(), Some("103 3"));
}

#[test]
fn a_table_a_cell_cannot_hold_stays_on_the_vm() {
    let f = "function f(int k): int { return T.M[k] ?? 0; }";
    for consts in [
        "public const Map<int, int?> M = [0 => 3, 1 => null];",
        "public const Map<int, int?> M = [0 => null];",
    ] {
        let (_, _, compiled) = built(consts, f);
        assert!(
            matches!(compiled, Err(JitError::Unsupported(_))),
            "{consts}"
        );
    }
    let nested = "public const Map<int, List<int>> M = [0 => [1, 2], 1 => [3]];";
    let (_, _, compiled) = built(nested, "function f(int k): int { return T.M[k][0]; }");
    assert!(matches!(compiled, Err(JitError::Unsupported(_))));
    // The language writes no empty constant; the bytecode could hold one.
    let empty = Value::List(std::rc::Rc::new(Vec::new()));
    assert!(const_kind(0, 0, &empty).is_none());
}

/// A constant as a value, not read by a key: the word native code holds for it is no handle.
#[test]
fn a_constant_that_is_more_than_read_stays_with_the_vm() {
    let consts = "public const Map<int, int> M = [0 => 3, 1 => 5]; \
                  public const Map<int, int> N = [0 => 4, 1 => 6]; \
                  public const Map<string, int> S = [\"a\" => 1, \"b\" => 2]; \
                  public const List<int> L = [7, 8];";
    for f in [
        "function f(int k): Map<int, int> { return T.M; }",
        "function f(int k): Map<string, int> { return T.S; }",
        "function f(int k): List<int> { return T.L; }",
        "function g(Map<int, int> m, int k): int { return m[k]; } function f(int k): int { return g(T.M, k); }",
        "function g(Map<string, int> m): int { return m[\"a\"]; } function f(int k): int { return g(T.S); }",
        "function g(List<int> l, int k): int { return l[k]; } function f(int k): int { return g(T.L, k); }",
        "function f(int k): bool { return T.M == T.N; }",
        "function f(int k): bool { return T.M == T.M; }",
        "function f(int k): int { return [T.M, T.N][k][0]; }",
        "function f(int k): int { return (if (k > 0) { T.M } else { T.N })[k]; }",
        "function f(int k): int { mutable Map<int, int> m = T.M; if (k > 0) { m = T.N; } return m[k]; }",
        "function f(int k): int { mutable int all = 0; for (int v in T.L) { all = all + v; } return all; }",
        "function f(int k): int { mutable int all = 0; for (int i, int v in T.M) { all = all + i * v; } return all; }",
        "function f(int k): int { mutable List<int> l = T.L; l[k] = 1; return l[0] * 10 + T.L[k]; }",
        "function f(int k): int { mutable Map<string, int> m = T.S; m[\"a\"] = k; return m[\"a\"] * 10 + T.S[\"a\"]; }",
        "function f(int k): int { return Map.size(T.S) + Map.size(T.M); }",
        "class Box { constructor(public Map<int, int> m) {} } function f(int k): int { return new Box(T.M).m[k]; }",
    ] {
        assert!(built(consts, f).2.is_err(), "{f}");
    }
}

/// The search for a key goes on from the last pair of the table to the first.
#[test]
fn a_key_past_the_last_pair_is_found_at_the_first() {
    let keys = [21, 55, 76, 110];
    let last = |k: &i64| k.wrapping_mul(super::const_tables::MIX) as u64 >> 59 == 31;
    assert!(
        keys.iter().all(last),
        "they start at the last pair of any table up to 32"
    );
    let f = "function f(int k): int { return T.M[k]; }";
    for n in 2..=keys.len() {
        let entries: Vec<String> = keys[..n]
            .iter()
            .map(|k| format!("{k} => {}", k + 1))
            .collect();
        let m = format!("public const Map<int, int> M = [{}];", entries.join(", "));
        assert_eq!(agreed(&m, f, &ints((-2..20).chain(keys))), n);
    }
}

#[test]
fn one_table_serves_every_use_of_a_constant() {
    let consts = "public const Map<int, int> M = [0 => 3, 1 => 5]; \
                  public const Map<int, int> N = [0 => 3, 1 => 5]; \
                  public const Map<int, int> O = [1 => 3, 2 => 5];";
    let f = "function f(int k): int { return T.M[k] + T.M[k] + T.N[k] + T.O[k]; }";
    let (_, _, compiled) = built(consts, f);
    assert_eq!(compiled.expect("native").tables(), 2);
}

fn texts(keys: &[&str]) -> Vec<Value> {
    keys.iter()
        .map(|k| Value::Str(crate::phstr::PhStr::new(k)))
        .collect()
}

const LONG: &str = "a key of more bytes than a slot holds";

#[test]
fn a_map_keyed_by_strings_is_read_natively() {
    let near =
        "public const Map<string, int> M = [\"a\" => 1, \"b\" => 2, \"\" => 3, \"\u{e9}\" => 4];";
    let long = format!(
        "public const Map<string, int> M = [\"a\" => 1, \"{LONG}\" => 2, \"b\" => 3, \"{LONG}!\" => 4];"
    );
    let get = "function f(string k): int { return T.M[k]; }";
    let has = "function f(string k): bool { return Map.has(T.M, k); }";
    let other = format!("{LONG}?");
    let bang = format!("{LONG}!");
    // The longest text a slot holds, and one byte more.
    let (fits, over) = (
        "k".repeat(crate::phstr::INLINE_CAP),
        "k".repeat(crate::phstr::INLINE_CAP + 1),
    );
    let edge = format!(
        "public const Map<string, int> M = [\"a\" => 1, \"{fits}\" => 2, \"{over}\" => 3];"
    );
    let keys = texts(&[
        "a",
        "b",
        "",
        "\u{e9}",
        "c",
        "ab",
        "A",
        LONG,
        &bang,
        &other,
        &fits,
        &over,
        &over[1..],
        &fits[1..],
    ]);
    for (consts, hits) in [(near, 4), (long.as_str(), 4), (edge.as_str(), 4)] {
        assert_eq!(agreed(consts, get, &keys), hits, "{consts}");
        assert_eq!(agreed(consts, has, &keys), keys.len(), "{consts}");
    }
}

#[test]
fn a_key_made_at_run_time_finds_its_string() {
    let consts = format!(
        "public const Map<string, string> M = [\"x1\" => \"one\", \"{LONG}2\" => \"two\", \"x\" => \"\"];"
    );
    // Each key is a string of the run's own, which the read consumes: more of them than the arena holds.
    let f = format!(
        "function f(int n): int {{ mutable int all = 0; mutable int k = 0; while (k < 9000) {{ \
         string s = \"x{{n}}\"; string l = \"{LONG}{{n + 1}}\"; \
         if (Map.has(T.M, s) && Map.has(T.M, l) && T.M[\"x{{n}}\"] == \"one\" && T.M[l] == \"two\") \
         {{ all = all + 1; }} k = k + 1; }} return all; }}"
    );
    assert_eq!(agreed(&consts, &f, &ints(0..3)), 3);
    let (program, at, compiled) = built(&consts, &f);
    let compiled = compiled.expect("native");
    for (n, all) in [(1, 9000), (0, 0)] {
        let native = compiled.run_unboxed(&ints([n]), 1);
        assert!(
            matches!(native, JitRun::Value(Value::Int(m)) if m == all),
            "{n}: {native:?}"
        );
    }
    let _ = (program, at);
}

#[test]
fn a_string_is_the_same_key_in_two_tables() {
    let consts = "public const Map<string, int> M = [\"b\" => 1, \"a\" => 2]; \
                  public const Map<string, float> N = [\"c\" => 0.5, \"a\" => 1.5, \"z\" => 2.5]; \
                  public const Map<string, bool> O = [\"z\" => true, \"b\" => false];";
    let f = "function f(string k): float { \
             if (Map.has(T.O, k)) { return if (T.O[k]) { T.N[k] } else { 9.0 }; } \
             return T.N[k] * (T.M[\"b\"] as float); }";
    assert_eq!(agreed(consts, f, &texts(&["a", "b", "c", "z", "y"])), 4);
}

/// A string of a table is held like any constant string: a variable may take it, then one the code makes.
#[test]
fn a_string_that_is_read_may_change_places_with_one_that_is_made() {
    let m = "public const Map<int, string> M = [0 => \"zero\", 1 => \"one of the longer strings there are\"];";
    for f in [
        "function f(int k): string { mutable string s = T.M[k % 2]; for (int i in 0..k) { s = s + \"x\"; } return s; }",
        "function f(int k): string { mutable string s = \"a\"; for (int i in 0..k) { s = s + \"b\"; if (i == 2) { s = T.M[i % 2]; } } return s; }",
        "function f(int k): string { if (k > 2) { return T.M[k % 2]; } return T.M[0] + \"y\"; }",
    ] {
        assert_eq!(agreed(m, f, &ints(0..6)), 6);
    }
}

/// What entering native code costs may not grow with the table: every pinned string was walked at each entry.
#[test]
fn a_large_table_does_not_slow_down_a_small_function() {
    let time = |entries: usize| {
        let all: Vec<String> = (0..entries).map(|n| format!("\"k{n}\" => {n}")).collect();
        let consts = format!("public const Map<string, int> M = [{}];", all.join(", "));
        let f = "function f(string k): int { return T.M[k]; }";
        let (_, _, compiled) = built(&consts, f);
        let compiled = compiled.expect("native");
        let args = texts(&["k3"]);
        let run = || {
            let start = std::time::Instant::now();
            for _ in 0..2000 {
                let three = compiled.run_unboxed(&args, 1);
                assert!(matches!(three, JitRun::Value(Value::Int(3))));
            }
            start.elapsed()
        };
        (0..7).map(|_| run()).min().unwrap()
    };
    let (small, large) = (time(8), time(2000));
    assert!(
        large < small * 8,
        "{small:?} for 8 entries, {large:?} for 2000"
    ); // it was 27 times
}

/// A text one run registered is unknown to the next, which may hold another text in the same place.
#[test]
fn a_run_does_not_know_the_texts_of_the_last_one() {
    let consts = "public const Map<string, int> M = [\"a\" => 1, \"b\" => 2];";
    let made = "m[\"{put}z\"] = T.M[put];";
    // The items of a list are registered where it is made.
    let item = "List<string> all = [\"{put}z\", \"q\"]; m[all[0]] = T.M[put];";
    for body in [made, item] {
        let f = format!(
            "function f(string put, string ask): int {{
                mutable Map<string, int> m = [\"a\" => 0]; {body} return m[\"{{ask}}z\"]; }}"
        );
        let (_, _, compiled) = built(consts, &f);
        let compiled = compiled.expect("native");
        for (put, ask, want) in [("a", "a", 1), ("b", "a", 0), ("b", "b", 2), ("a", "b", 0)] {
            match compiled.run_unboxed(&texts(&[put, ask]), 1) {
                JitRun::Value(Value::Int(got)) => assert_eq!(got, want, "{body} {put} {ask}"),
                JitRun::Fault(m) if want == 0 => assert_eq!(m, REDO_ON_VM), // no such key
                other => panic!("{body} {put} {ask}: {other:?}"),
            }
        }
    }
}
