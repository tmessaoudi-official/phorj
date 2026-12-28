//! Lists and maps as parameters of native code (PERF-COLLECTION-PARAMETER). Every program runs on the three
//! engines; the counts say that native code ran the loop to its end and gave nothing back to the VM.

use super::hot_loops::{engines, program};
use super::*;
use crate::jit::handles::take_most_held;

const SUM: &str = "function sum(List<int> xs): int { mutable int t = 0; for (int x in xs) { t = t + x; } return t; }";

/// Runs `main` beside `functions`: its output is `want`, its loop ran natively, and nothing native code
/// started was given back.
#[track_caller]
fn native(what: &str, functions: &str, main: &str, want: &str) {
    let given_back = native_main(what, functions, main, want);
    assert_eq!(given_back, (0, 0), "{what}: calls and loops given back");
}

/// The same, but what native code gave back of the other functions is the caller's to judge.
#[track_caller]
fn native_main(what: &str, functions: &str, main: &str, want: &str) -> (u64, u64) {
    let imports = ["List", "Map", "String", "Runtime.Error"];
    let used: Vec<&str> = imports
        .into_iter()
        .filter(|i| match *i {
            "Runtime.Error" => functions.contains("Error"),
            i => format!("{functions}{main}").contains(&format!("{i}.")),
        })
        .collect();
    take_most_held();
    let (out, cache, main) = engines(&program(&used, functions, main));
    assert_eq!(out.as_deref(), Ok(want), "{what}");
    // What came in from the frame, and what the last round had in hand.
    let held = take_most_held();
    assert!(held <= 6, "{what}: a loop ended with {held} values held");
    assert!(
        cache.runs_loop(main),
        "{what}: the loop of main is not native"
    );
    (cache.redos, cache.loop_redos)
}

#[test]
fn a_loop_passes_a_list_to_a_function_that_walks_it() {
    let hot = |call: &str| {
        format!(
            "List<int> xs = [1, 2, 3, 4, 5]; List<string> names = [\"a\", \"bc\", \"a name longer than twenty-two bytes\"]; \
             mutable int t = 0; mutable int i = 0; while (i < 9000) {{ t = t + {call}; i = i + 1; }} \
             Output.printLine(\"{{t}} {{xs[4]}} {{names[1]}}\");"
        )
    };
    native("integers", SUM, &hot("sum(xs)"), "135000 5 bc\n");
    let lengths = "function lengths(List<string> xs): int { mutable int t = 0; for (string x in xs) { t = t + String.length(x); } return t; }";
    native("strings", lengths, &hot("lengths(names)"), "342000 5 bc\n");
    let first = "function first(List<int> xs, int k): int { for (int x in xs) { if (x > k) { return x; } } return -1; }";
    native(
        "a return inside",
        first,
        &hot("first(xs, i % 7)"),
        "16720 5 bc\n",
    );
    let twice = "function twice(List<int> xs): int { mutable int t = 0; for (int x in xs) { if (x == 2) { continue; } if (x == 5) { break; } t = t + x; } \
        for (int x in xs) { t = t + x; } return t; }";
    native("walked twice", twice, &hot("twice(xs)"), "207000 5 bc\n");
}

/// The walk of a list that came in from the frame, inside a loop of the same function.
#[test]
fn a_loop_walks_an_outer_list_every_round() {
    let main = "List<int> xs = [7, 8, 9]; mutable int t = 0; mutable int i = 0; \
        while (i < 9000) { for (int x in xs) { for (int y in xs) { t = t + x * y; } } i = i + 1; } \
        Output.printLine(\"{t} {xs[0]}\");";
    native("nested", "", main, "5184000 7\n");
}

/// A list built in the loop is a record, lent as it is; the caller goes on growing it.
#[test]
fn a_list_built_in_the_loop_is_passed_on() {
    let main = "mutable int t = 0; mutable int i = 0; \
        while (i < 9000) { mutable List<int> ys = [i]; ys = List.append(ys, 1); int a = sum(ys); ys = List.append(ys, 2); \
          t = t + a + sum(ys) + List.length(ys); i = i + 1; } \
        Output.printLine(\"{t}\");";
    native("built", SUM, main, "81054000\n");
    // More lists alive at once than there are records.
    let deep = "function sum(List<int> xs): int { mutable int t = 0; for (int x in xs) { t = t + x; } return t; }\n\
        function deep(int n): int { if (n == 0) { return 0; } mutable List<int> ys = [n]; ys = List.append(ys, 1); int below = deep(n - 1); return below + sum(ys); }";
    let main = "mutable int t = 0; mutable int i = 0; while (i < 6000) { t = t + deep(12); i = i + 1; } Output.printLine(\"{t}\");";
    native("deep", deep, main, "540000\n");
}

#[test]
fn a_loop_passes_a_map_to_a_function_that_reads_it() {
    let at = "function at(Map<string, int> m, string k): int { return m[k]; }\n\
        function has(Map<string, int> m, string k): int { if (Map.has(m, k)) { return m[k]; } return 100; }";
    let main = |map: &str, a: &str, b: &str| {
        format!(
            "Map<string, int> m = {map}; mutable int t = 0; mutable int i = 0; \
             while (i < 9000) {{ t = t + at(m, \"{a}\") + has(m, \"{b}\") + has(m, \"none\") + m[\"{a}\"]; i = i + 1; }} \
             Output.printLine(\"{{t}} {{Map.size(m)}}\");"
        )
    };
    let small = "[\"a\" => 1, \"é\" => 2, \"a\" => 3]";
    native("short keys", at, &main(small, "a", "é"), "972000 2\n");
    let long = "[\"a key longer than twenty-two bytes\" => 1, \"b\" => 2]";
    let key = "a key longer than twenty-two bytes";
    native("a long key", at, &main(long, key, "b"), "936000 2\n");
    native("both long", at, &main(long, key, key), "927000 2\n");
}

/// A map too large for the arena stays a boxed map; its lookups go through the helper.
#[test]
fn a_large_map_is_passed_on() {
    let functions = "function at(Map<string, int> m, string k): int { return m[k]; }\n\
        function build(int n): Map<string, int> { mutable Map<string, int> m = [\"k0\" => 0]; for (int i in 0..n) { m[\"k{i}\"] = i; } return m; }";
    for (n, want) in [(200, "1791000 200\n"), (5000, "44991000 5000\n")] {
        let last = n - 1;
        let main = format!(
            "Map<string, int> m = build({n}); mutable int t = 0; mutable int i = 0; \
             while (i < 9000) {{ t = t + at(m, \"k{last}\"); i = i + 1; }} Output.printLine(\"{{t}} {{Map.size(m)}}\");"
        );
        native(&format!("{n} pairs"), functions, &main, want);
    }
}

/// A map written in a loop is a builder, lent as it is; the caller goes on writing it.
#[test]
fn a_map_written_in_the_loop_is_passed_on() {
    let functions = "function at(Map<string, int> m, string k): int { return m[k]; }\n\
        function has(Map<string, int> m, string k): int { if (Map.has(m, k)) { return 1; } return 0; }\n\
        function work(int n): int { mutable Map<string, int> m = [\"a\" => 0]; mutable int t = 0; mutable int i = 0; \
          while (i < n) { m[\"a\"] = i; m[\"b\"] = 1; int before = at(m, \"a\"); m[\"a\"] = 5; \
            t = t + before + at(m, \"a\") + m[\"b\"] + has(m, \"b\") + has(m, \"c\"); i = i + 1; } return t; }";
    let main = "mutable int t = 0; mutable int i = 0; while (i < 5000) { t = t + work(3); i = i + 1; } Output.printLine(\"{t}\");";
    native("written", functions, main, "120000\n");
}

/// A throw leaves the walk; the catch reads the same list again.
#[test]
fn a_throw_out_of_a_walk_leaves_the_list_whole() {
    let functions = "class BadError implements Error { constructor(public string message) {} }\n\
        function check(List<int> xs, int limit): int throws BadError { mutable int t = 0; for (int x in xs) { if (x > limit) { throw new BadError(\"over\"); } t = t + x; } return t; }\n\
        function safe(List<int> xs, int limit): int { try { return check(xs, limit); } catch (BadError e) { mutable int t = 1000; for (int x in xs) { t = t + x; } return t; } }";
    let main = "List<int> xs = [1, 2, 3]; mutable int t = 0; mutable int i = 0; \
        while (i < 9000) { t = t + safe(xs, i % 4); i = i + 1; } Output.printLine(\"{t} {xs[2]}\");";
    // The VM ran `check` until the loop of `main` was hot; a loop that throws goes back to it.
    let given_back = native_main("throw", functions, main, "6804000 3\n");
    assert_eq!(given_back, (0, 1));
}

/// A list or map nothing holds any longer is the call's alone: freed when the callee is back, also when it
/// threw. A map literal takes arena space for the whole run, so those loops stay short.
#[test]
fn a_new_list_is_freed_after_the_call() {
    let functions = "class BadError implements Error { constructor(public string message) {} }\n\
        function up(int n): List<int> { mutable List<int> xs = [n]; xs = List.append(xs, 1); return xs; }\n\
        function names(int n): List<string> { mutable List<string> xs = [\"a name longer than twenty-two bytes {n}\"]; xs = List.append(xs, \"b{n}\"); return xs; }\n\
        function size(List<string> xs): int { mutable int t = 0; for (string x in xs) { t = t + String.length(x); } return t; }\n\
        function first(List<int> xs, int k): int throws BadError { if (k == 0) { throw new BadError(\"none\"); } return xs[0] + List.length(xs); }\n\
        function at(Map<string, int> m, string k): int { return m[k]; }\n\
        function safe(int i): int { try { return first(up(i), i % 2); } catch (BadError e) { return 1; } }";
    let functions = format!("{SUM}\n{functions}");
    for (what, rounds, call, want) in [
        ("a result", 20000, "sum(up(i % 9))", "99993\n"),
        ("strings", 20000, "size(names(i % 9))", "780000\n"),
        ("a throw", 20000, "safe(i % 10)", "80000\n"),
        ("a map", 5000, "at([\"a\" => i % 9], \"a\")", "19990\n"),
        (
            "a map read in place",
            5000,
            "[\"a\" => i % 9][\"a\"]",
            "19990\n",
        ),
    ] {
        let main = format!(
            "mutable int t = 0; mutable int i = 0; while (i < {rounds}) {{ t = t + {call}; i = i + 1; }} Output.printLine(\"{{t}}\");"
        );
        native(what, &functions, &main, want);
    }
}

/// Who else may hold the word while it is lent: the same call twice, functions that pass it back and forth,
/// one that keeps it.
#[test]
fn a_lent_word_stays_its_owners() {
    let functions = "function both(List<int> xs, List<int> ys): int { mutable int t = 0; for (int x in xs) { for (int y in ys) { t = t + x * y; } } return t; }\n\
        function even(List<int> xs, int n): int { if (n == 0) { return sum(xs); } return odd(xs, n - 1); }\n\
        function odd(List<int> xs, int n): int { if (n == 0) { return 0 - sum(xs); } return even(xs, n - 1); }\n\
        function grown(List<int> xs): List<int> { return List.append(xs, 9); }\n\
        function last(List<int> xs): int { List<int> ys = grown(xs); return ys[List.length(ys) - 1] + List.length(xs); }";
    let functions = format!("{SUM}\n{functions}");
    for (what, call, want) in [
        ("twice the same", "both(xs, xs)", "324000 3\n"),
        ("each other", "even(xs, i % 6)", "0 3\n"),
        ("one that keeps it", "last(xs)", "108000 3\n"),
    ] {
        let main = format!(
            "List<int> xs = [1, 2, 3]; mutable int t = 0; mutable int i = 0; while (i < 9000) {{ t = t + {call}; i = i + 1; }} \
             Output.printLine(\"{{t}} {{List.length(xs)}}\");"
        );
        native(what, &functions, &main, want);
    }
}

/// A function that keeps what it is given, in each way there is, or hands it to one that does: the caller
/// reads its own afterwards, and it is what it was.
#[test]
fn what_a_function_keeps_is_its_own() {
    let functions = "class Box { constructor(public mutable List<int> xs) {} }\n\
        function same(List<int> xs): List<int> { return xs; }\n\
        function through(List<int> xs): int { List<int> ys = same(xs); return ys[0] + List.length(ys); }\n\
        function stored(List<int> xs, int i): int { Box b = new Box(xs); b.xs = List.append(b.xs, i); return b.xs[List.length(b.xs) - 1] + List.length(xs); }\n\
        function copied(List<int> xs, int i): int { mutable List<int> ys = xs; ys = List.append(ys, i); ys = List.append(ys, 1); return List.length(ys) * List.length(xs); }\n\
        function picked(List<int> xs, int i): int { mutable List<int> ys = [i]; if (i % 2 == 0) { ys = xs; } ys = List.append(ys, i); return List.length(ys) + ys[0]; }\n\
        function put(Map<string, int> m, int i): int { mutable Map<string, int> c = m; c[\"a\"] = i + 1; c[\"z\"] = 2; return c[\"a\"] + Map.size(c); }\n\
        function passed(Map<string, int> m, int i): int { return put(m, i) + m[\"a\"]; }\n\
        function named(Map<string, int> m, int i): int { Map<string, int> c = m; if (i % 2 == 0) { return c[\"a\"]; } return c[\"b\"]; }";
    let functions = format!("{SUM}\n{functions}");
    // Those that write a copy are the VM's for now.
    for (what, call, native) in [
        ("returned", "sum(same(xs))", true),
        ("returned by another", "through(xs)", true),
        ("stored", "stored(xs, i)", true),
        ("copied", "copied(xs, i)", false),
        ("one of two", "picked(xs, i)", false),
        ("a map copied", "put(m, i)", false),
        ("a map passed to that", "passed(m, i)", false),
        ("a map with a second name", "named(m, i)", false),
    ] {
        // `xs` and `m` are the loop's own records, taken again as soon as one is freed.
        let work = format!(
            "function work(int n): int {{ mutable int t = 0; mutable Map<string, int> m = [\"a\" => 7]; m[\"b\"] = 8; \
             for (int i in 0..n) {{ mutable List<int> xs = [i]; xs = List.append(xs, 3); m[\"a\"] = i; \
             t = (t * 31 + {call}) % 1000003; mutable List<int> next = [9]; next = List.append(next, 9); \
             t = (t * 31 + sum(xs) + sum(next) + m[\"a\"] + m[\"b\"] + Map.size(m)) % 1000003; }} return t; }}"
        );
        let functions = format!("{functions}\n{work}");
        let main = "for (int r in 0..6) { Output.printLine(\"{work(40 + r)}\"); }";
        let (out, cache, _) = engines(&program(&["List", "Map"], &functions, main));
        assert!(out.is_ok(), "{what}");
        assert_eq!(
            cache.hits > 0,
            native,
            "{what}: {} calls ran natively",
            cache.hits
        );
    }
}

/// Lists and maps in the fields of an object, lent by its methods and to them.
#[test]
fn a_field_is_lent() {
    let functions = "class Bag { constructor(public mutable List<int> xs, public Map<string, int> m) {} \
          function own(int k): int { return sum(this.xs) + at(this.m, \"a\") + k; } \
          function given(List<int> ys, Map<string, int> n): int { return sum(ys) + sum(this.xs) + at(n, \"b\"); } }\n\
        function at(Map<string, int> m, string k): int { return m[k]; }\n\
        function work(int n): int { Bag bag = new Bag([1, 2, 3], [\"a\" => 9]); Map<string, int> m = [\"b\" => 17]; mutable int t = 0; mutable int i = 0; \
          while (i < n) { t = t + bag.own(i % 3) + bag.given([i % 5, 1], m) + sum(bag.xs); i = i + 1; } return t; }";
    let functions = format!("{SUM}\n{functions}");
    let main = "Output.printLine(\"{work(9000)}\");";
    let (out, cache, _) = engines(&program(&[], &functions, main));
    assert_eq!(out.as_deref(), Ok("432000\n"));
    assert_eq!((cache.hits, cache.redos, cache.loop_redos), (1, 0, 0));
}

/// `List.contains` on a list the graph holds in the VM's form (`ys`: `xs` lives on, so the append copies):
/// the search ends at the first hit, wherever that is, and finds nothing that is not there.
#[test]
fn a_boxed_list_is_searched_where_it_is() {
    let functions = "function build(int n): List<int> { mutable List<int> xs = [5]; \
          for (int i in 1..n) { xs = List.append(xs, i + 10); } return xs; }\n\
        function work(int n, int x): int { List<int> xs = build(n); List<int> ys = List.append(xs, 7); \
          mutable int t = 0; for (int i in 0..9) { if (List.contains(ys, x)) { t = t + 1; } } \
          return t * 10 + List.length(ys) - List.length(xs); }";
    let main = "for (int x in [5, 11, 7, 6]) { Output.printLine(\"{work(3000, x)}\"); }";
    let (out, cache, _) = engines(&program(&["List"], functions, main));
    assert_eq!(out.as_deref(), Ok("91\n91\n91\n1\n"));
    assert!(
        cache.hits >= 4 && cache.redos == 0,
        "{} native calls",
        cache.hits
    );
}

/// A long string that a list, a map or a comparison takes is shared, as on the VM: copying it made the cost
/// of a read grow with its length, and the copy had lost the count of its characters and its hash.
#[test]
fn the_helpers_share_a_long_string() {
    let mut ctx = UbCtx::new(&[]);
    let long = "0123456789".repeat(5);
    let word = ctx.alloc(Value::Str(crate::phstr::PhStr::new(&long)));
    let at = |ctx: &UbCtx, w: i64| ctx.str_bytes(w).expect("a string").as_ptr();
    let here = at(&ctx, word);
    let list = rt_u_list_new(&mut ctx, 0);
    assert_eq!(rt_u_list_push(&mut ctx, list, word, 0), 0);
    let first = rt_u_index(&mut ctx, list, 0, 0);
    assert_eq!(at(&ctx, first), here, "pushed on a list, and read again");
    let copy = rt_u_clone_value(&mut ctx, word, 2);
    let record = rt_u_str_list_acc_append(&mut ctx, UB_TAG_FLAT, copy);
    assert_ne!(record & UB_TAG_ACLS, 0, "a record");
    let first = rt_u_index(&mut ctx, record, 0, 0);
    assert_eq!(at(&ctx, first), here, "read from a record");
    let Some(Value::Str(out)) = ctx.materialize(word, 2) else {
        panic!("a string");
    };
    assert_eq!(out.as_bytes().as_ptr(), here, "handed to the VM");
}
