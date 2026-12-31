//! A small map is given back when nothing names it any more, so a loop that makes a map in every round runs to its
//! end in native code, also with a key it has not seen before. As in [`super::set_reuse`]: the output is the oracle's,
//! no native run was repeated on the VM, and nothing is held at its end.

use super::*;
use crate::jit::handles::take_most_held;

/// Runs `body` as `bench` for `iters` rounds: the oracle's output, natively to the end, with nothing left behind.
fn stays_native(body: &str, iters: usize) -> String {
    let (out, held) = native_and_held("", body, iters);
    assert_eq!(held, 0, "values still held at the end");
    out
}

fn native_and_held(functions: &str, body: &str, iters: usize) -> (String, usize) {
    let src = format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         import Core.Output;\nimport Core.List;\nimport Core.Map;\nimport Core.String;\n{functions}\
         function bench(int iters): int {{\n mutable int acc = 0;\n mutable int i = 0;\n{body}\n return acc;\n}}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
         Output.printLine(\"{{bench({iters})}}\"); }}"
    );
    let oracle = crate::cli::cmd_treewalk(&src).expect("oracle runs");
    let program = compile_source(&src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    take_most_held();
    let native = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("native run ok");
    assert_eq!(native, oracle, "native output must be the oracle's");
    let cache = cache.borrow();
    assert_eq!(cache.redos, 0, "the native run was repeated on the VM");
    assert!(cache.hits > 0, "bench must run natively");
    (native, take_most_held())
}

#[test]
fn a_loop_that_makes_a_map_with_a_new_key_each_round_stays_native() {
    stays_native(
        "while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4]; acc = acc + Map.size(m) + m[\"b\"] % 7 + m[\"k{i}\"];\n\
         if (Map.has(m, \"k{i - 1}\")) { acc = acc + 1000; } if (Map.has(m, \"k{i}\")) { acc = acc + 10; } i = i + 1; }",
        6000,
    );
}

#[test]
fn the_keys_of_a_new_map_outlive_it() {
    let (_, held) = native_and_held(
        "",
        "mutable string last = \"\"; mutable List<string> kept = [\"none\"];\n\
         while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4]; List<string> ks = Map.keys(m);\n\
         acc = acc + String.length(ks[i % List.length(ks)]) + String.length(last) * 10 + String.length(kept[0]);\n\
         last = ks[1]; if (last == \"k{i}\") { acc = acc + 100; } if (i % 3 == 0) { kept = Map.keys([\"x{i}\" => 1]); } i = i + 1; }",
        6000,
    );
    assert_eq!(held, 0);
}

#[test]
fn the_values_of_a_new_map_are_those_of_this_round() {
    stays_native(
        "while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4, \"c\" => 0 - i]; List<int> vs = Map.values(m);\n\
         acc = acc + vs[i % List.length(vs)] % 7 + vs[2] % 5; i = i + 1; }",
        6000,
    );
}

#[test]
fn merge_and_union_of_new_maps_keep_the_order_and_the_right_value() {
    stays_native(
        "Map<string, int> a = [\"a\" => 1, \"b\" => 2, \"c\" => 3];\n\
         while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4]; Map<string, int> u = Map.merge(a, m); Map<string, int> v = Map.union(m, a); Map<string, int> w = Map.union(a, m);\n\
         acc = acc + Map.size(u) + u[\"b\"] % 7 + w[\"b\"] * 10 + v[\"b\"] % 5 + String.length(Map.keys(u)[3]) * 100\n\
         + Map.values(v)[2] + Map.size(Map.merge(m, [\"z\" => i])); i = i + 1; }",
        6000,
    );
}

#[test]
fn a_repeated_key_in_a_literal_keeps_its_place_and_its_last_value() {
    stays_native(
        "while (i < iters) { Map<string, int> m = [\"a{i}\" => 1, \"b\" => 2, \"a{i}\" => 3 + i % 4];\n\
         acc = acc + Map.size(m) * 100 + Map.values(m)[0]; i = i + 1; }",
        6000,
    );
}

#[test]
fn a_write_to_a_new_map_changes_this_map_only() {
    stays_native(
        "while (i < iters) { mutable Map<string, int> m = [\"b\" => i, \"k{i}\" => 4]; Map<string, int> before = [\"b\" => 7];\n\
         m[\"b\"] = 5; m[\"n{i}\"] = 9; acc = acc + Map.size(m) * 100 + m[\"b\"] + m[\"n{i}\"] + before[\"b\"]; i = i + 1; }",
        6000,
    );
}

#[test]
fn a_map_that_grows_past_a_small_one_keeps_every_pair() {
    // From eight pairs on it is a table of registered keys, all of them of the program.
    stays_native(
        "while (i < iters) { mutable Map<string, int> m = [\"a\" => i, \"b\" => 1]; mutable int j = 0;\n\
         while (j < 12) { m[\"k{j}\"] = j * i; j = j + 1; }\n\
         acc = acc + Map.size(m) * 1000 + m[\"k11\"] % 13 + m[\"k3\"] % 11 + m[\"a\"] % 3; i = i + 1; }",
        3000,
    );
}

/// How large its table is stands in the word that names the map: every growth must give a new word, and each read and
/// write after it must use that one.
#[test]
fn a_map_is_read_and_written_between_its_growths() {
    stays_native(
        "mutable Map<string, int> m = [\"a\" => 1]; mutable Map<string, int> n = [\"a\" => 5];\n\
         while (i < iters) { m[\"k{i}\"] = i; m[\"a\"] = m[\"a\"] + 1; if (i % 3 == 0) { n[\"k{i}\"] = m[\"a\"]; }\n\
         acc = acc + m[\"a\"] % 7 + m[\"k{i}\"] % 5 + m[\"k{i / 2}\"] % 3 + n[\"k{i - i % 3}\"] % 11 + n[\"a\"]; i = i + 1; }\n\
         acc = acc + Map.size(m) * 100 + Map.size(n);",
        1500,
    );
}

#[test]
fn a_map_set_to_one_new_pair_each_round_stays_native() {
    stays_native(
        "mutable Map<string, int> m = [\"a\" => 1];\n\
         while (i < iters) { m = [\"k{i}\" => i]; m[\"x\"] = 1; acc = acc + Map.size(m) + m[\"k{i}\"] % 7; i = i + 1; }",
        6000,
    );
}

#[test]
fn a_merge_too_large_for_a_small_map_is_still_native() {
    stays_native(
        "Map<string, int> a = [\"a\" => 1, \"b\" => 2, \"c\" => 3, \"d\" => 4, \"e\" => 5, \"f\" => 6, \"g\" => 7];\n\
         while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4, \"l{i}\" => 5, \"m{i}\" => 6]; Map<string, int> u = Map.merge(a, m);\n\
         acc = acc + Map.size(u) + u[\"b\"] % 7 + u[\"m{i}\"] + Map.values(u)[9]; i = i + 1; }",
        6000,
    );
}

#[test]
fn a_new_map_can_be_walked_by_a_function_and_kept_in_a_list() {
    // Both take the sealed form, whose space is not given back: fewer rounds.
    let (_, held) = native_and_held(
        "",
        "while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4]; Map<string, int> d = Map.map(m, function(int v) => v * 2);\n\
         List<Map<string, int>> l = [m, [\"b\" => 3]]; acc = acc + d[\"b\"] % 7 + l[i % 2][\"b\"] % 5 + d[\"k{i}\"]; i = i + 1; }",
        220,
    );
    assert_eq!(held, 0);
}

/// The same once maps are small ones: a list holds no count of its maps, so it must hold the sealed form.
#[test]
fn a_small_map_can_be_kept_in_a_list() {
    let (_, held) = native_and_held(
        "",
        &format!(
            "{FILL} while (i < iters) {{ Map<string, int> m = [\"b\" => i, \"k{{i}}\" => 4]; List<Map<string, int>> l = [m, [\"b\" => 3]];\n\
             Map<string, int> other = [\"b\" => 900, \"z{{i}}\" => 1]; acc = acc + l[i % 2][\"b\"] % 5 + Map.size(other); i = i + 1; }}"
        ),
        200,
    );
    assert_eq!(held, 0);
}

/// Sixteen lists of keys and values are kept, so a loop over a few maps makes none twice.
#[test]
fn the_keys_and_values_of_eight_maps_are_kept() {
    let maps: String = (0..8)
        .map(|k| {
            let pairs: Vec<String> = (0..12).map(|p| format!("\"k{k}x{p}\" => {p}")).collect();
            format!("Map<string, int> m{k} = [{}];\n", pairs.join(", "))
        })
        .collect();
    let reads: String = (0..8)
        .map(|k| {
            format!(
                "acc = acc + String.length(Map.keys(m{k})[i % 12]) + Map.values(m{k})[i % 12]; "
            )
        })
        .collect();
    crate::jit::handles::take_slow_calls();
    stays_native(
        &format!("{maps} while (i < iters) {{ {reads} i = i + 1; }}"),
        500,
    );
    assert_eq!(
        crate::jit::handles::take_slow_calls(),
        0,
        "lists made again"
    );
}

/// The first lookup with a text read from a built list leaves in it what the next ones need to be done inline.
#[test]
fn a_key_from_a_built_list_is_looked_up_inline() {
    crate::jit::handles::take_slow_calls();
    stays_native(
        "Map<string, int> m = [\"k0\" => 1, \"k1\" => 2, \"k2\" => 3]; mutable List<string> ks = [\"k0\"];\n\
         mutable int j = 1; while (j < 3) { ks = List.append(ks, \"k{j}\"); j = j + 1; }\n\
         while (i < iters) { string k = ks[i % 3]; mutable int r = 0; while (r < 20) { acc = acc + m[k]; r = r + 1; } i = i + 1; }",
        500,
    );
    // The first lookup with each text at most.
    let slow = crate::jit::handles::take_slow_calls();
    assert!(slow <= 500, "{slow} of 10,000 lookups were slow");
}

/// The same for a key the map does not have, but another one does.
#[test]
fn a_missing_key_from_a_built_list_is_looked_up_inline() {
    crate::jit::handles::take_slow_calls();
    stays_native(
        "Map<string, int> m = [\"k0\" => 1, \"k1\" => 2]; Map<string, int> o = [\"z0\" => 1, \"z1\" => 2, \"z2\" => 3];\n\
         mutable List<string> ks = [\"z0\"]; mutable int j = 1; while (j < 3) { ks = List.append(ks, \"z{j}\"); j = j + 1; }\n\
         while (i < iters) { string k = ks[i % 3]; mutable int r = 0; while (r < 20) { if (Map.has(m, k)) { acc = acc + 1000; } r = r + 1; }\n\
         acc = acc + o[k]; i = i + 1; }",
        500,
    );
    let slow = crate::jit::handles::take_slow_calls();
    assert!(slow <= 500, "{slow} of 10,500 lookups were slow");
}

/// A small map that is read often has a sealed copy, and a key found in it is looked up there the next time.
#[test]
fn a_built_key_of_a_small_map_is_looked_up_inline() {
    crate::jit::handles::take_slow_calls();
    stays_native(
        &format!(
            "{FILL} Map<string, int> m = [\"b\" => 3, \"c\" => 4]; mutable List<string> ks = [\"b\"]; string e = String.trim(\" \");\n\
             ks = List.append(ks, \"b{{e}}\"); ks = List.append(ks, \"c{{e}}\");\n\
             while (i < iters) {{ string k = ks[i % 3]; mutable int r = 0; while (r < 20) {{ acc = acc + m[k]; r = r + 1; }} i = i + 1; }}"
        ),
        500,
    );
    let slow = crate::jit::handles::take_slow_calls();
    assert!(slow <= 600, "{slow} of 10,000 lookups were slow");
}

/// With no room to seal its maps a list holds words that stand for no map: only the read of one goes to the VM, and
/// nothing is left behind.
#[test]
fn a_list_of_maps_that_is_not_read_stays_native() {
    let out = stays_native(
        "while (i < iters) { Map<string, int> m = [\"b\" => i, \"c\" => 4]; List<Map<string, int>> l = [m, m];\n\
         if (i < 50) { acc = acc + l[1][\"b\"]; } acc = acc + m[\"b\"] % 7; i = i + 1; }",
        6000,
    );
    assert_eq!(out, "19222\n");
}

/// A map made anew with a known key takes no space, so it is a builder still, which is written inline.
#[test]
fn a_map_made_anew_with_a_known_key_is_written_inline() {
    crate::jit::handles::take_slow_calls();
    stays_native(
        &format!(
            "{FILL} mutable Map<string, int> m = [\"b\" => 0]; while (i < iters) {{ m = [\"b\" => i]; m[\"c\"] = 1; mutable int r = 0;\n\
             while (r < 200) {{ m[\"c\"] = m[\"c\"] + r; r = r + 1; }} acc = acc + m[\"c\"] % 7 + m[\"b\"]; i = i + 1; }}"
        ),
        100,
    );
    let slow = crate::jit::handles::take_slow_calls();
    assert!(slow < 1000, "{slow} of 40,000 reads and writes were slow");
}

/// Each new key takes a place for good, so a loop of them goes on with small maps before there is none left.
#[test]
fn a_map_made_anew_and_given_a_new_key_each_round_stays_native() {
    stays_native(
        &format!(
            "{FILL} mutable Map<string, int> m = [\"b\" => 0]; while (i < iters) {{ m = [\"b\" => i]; m[\"k{{i}}\"] = 2;\n\
             acc = acc + m[\"k{{i}}\"] + m[\"b\"] % 7; i = i + 1; }}"
        ),
        20_000,
    );
}

#[test]
fn a_function_gives_its_maps_back_when_it_returns() {
    let f = "function f(int n): int { Map<string, int> m = [\"b\" => n, \"k{n}\" => 4];\n\
        if (n % 3 == 0) { return Map.size(m); } Map<string, int> t = Map.merge(m, [\"q{n}\" => 2]);\n\
        if (n % 3 == 1) { return Map.size(t) + 10; } return t[\"q{n}\"] + m[\"b\"] % 9 + 100; }\n\
        function g(Map<string, int> m, int n): int { return m[\"k{n}\"] + Map.size(m); }\n";
    let (_, held) = native_and_held(
        f,
        "while (i < iters) { acc = acc + f(i) + g([\"k{i}\" => i % 5, \"z\" => 1], i); i = i + 1; }",
        6000,
    );
    assert_eq!(held, 0);
}

#[test]
fn a_merge_gives_back_a_map_that_only_it_was_given() {
    stays_native(
        "while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4];\n\
         Map<string, int> u = Map.merge([\"q{i}\" => 1], m); Map<string, int> v = Map.union(Map.merge([\"b\" => 2], u), m);\n\
         acc = acc + Map.size(u) + Map.size(v) * 10 + v[\"b\"] % 7; i = i + 1; }",
        6000,
    );
}

#[test]
fn the_kept_key_lists_leave_room_for_a_map_that_is_written() {
    // Each sealed map keeps the list of its keys until the run ends, and a write to a map needs a record too.
    let maps: Vec<String> = (0..20).map(|n| format!("[\"a{n}\" => {n}]")).collect();
    let body = format!(
        "List<Map<string, int>> l = [{}]; mutable Map<string, int> m = [\"a\" => 0];\n\
         while (i < iters) {{ List<string> ks = Map.keys(l[i % 20]); acc = acc + String.length(ks[0]); i = i + 1; }}\n\
         m[\"b\"] = 3; acc = acc + Map.size(m) * 1000;",
        maps.join(", ")
    );
    let (_, held) = native_and_held("", &body, 200);
    assert_eq!(held, 0);
}

#[test]
fn an_empty_key_and_a_long_key_answer_like_the_oracle() {
    stays_native(
        "while (i < iters) { Map<string, int> m = [\"a key of more than twenty-two bytes {i}\" => i, \"b\" => 1];\n\
         acc = acc + Map.size(m) + m[\"a key of more than twenty-two bytes {i}\"] % 7;\n\
         Map<string, int> s = [\"twenty-two bytes {i % 9} ab\" => 3, \"\" => i % 4]; acc = acc + s[\"twenty-two bytes {i % 9} ab\"] + s[\"\"]; i = i + 1; }",
        3000,
    );
}

/// Rounds that use up the space of the sealed maps, so what follows makes small ones.
const FILL: &str = "mutable int n = 0; while (n < 1000) { Map<string, int> t = [\"b\" => n, \"t{n}\" => 4]; acc = acc + Map.size(t); n = n + 1; }\n";

#[test]
fn a_small_map_walked_in_every_round_stays_native() {
    stays_native(
        &format!(
            "{FILL} mutable Map<string, int> m = [\"b\" => 3, \"c\" => 4];\n\
             while (i < iters) {{ if (i == 3000) {{ m[\"c\"] = 50; }} Map<string, int> d = Map.map(m, function(int v) => v * 2);\n\
             Map<string, int> f = Map.filter(m, function(int v) => v > 3); acc = acc + d[\"c\"] + Map.size(f) * 7 + m[\"b\"]; i = i + 1; }}"
        ),
        6000,
    );
}

#[test]
fn a_large_merge_with_a_small_map_can_be_written() {
    stays_native(
        &format!(
            "{FILL} Map<string, int> a = [\"a\" => 1, \"b\" => 2, \"c\" => 3, \"d\" => 4, \"e\" => 5, \"f\" => 6, \"g\" => 7];\n\
             Map<string, int> m = [\"x\" => 1, \"y\" => 2, \"b\" => 9];\n\
             while (i < iters) {{ mutable Map<string, int> u = Map.merge(a, m); u[\"b\"] = u[\"b\"] + i; u[\"z\"] = 1;\n\
             Map<string, int> w = Map.union(Map.merge(m, a), m); acc = acc + Map.size(u) * 100 + u[\"b\"] % 7 + u[\"y\"] + w[\"b\"]; i = i + 1; }}"
        ),
        6000,
    );
}

#[test]
fn a_map_that_starts_empty_in_every_round_stays_native() {
    stays_native(
        "while (i < iters) { mutable Map<string, int> m = new Map<string, int>(); acc = acc + Map.size(m); m[\"b\"] = i; m[\"c\"] = 2;\n\
         acc = acc + Map.size(m) * 10 + m[\"b\"] % 7; i = i + 1; }",
        9000,
    );
}

#[test]
fn a_small_map_read_often_answers_with_its_last_values() {
    crate::jit::handles::take_slow_calls();
    stays_native(
        &format!(
            "{FILL} mutable Map<string, int> m = [\"b\" => 3, \"c\" => 4];\n\
             while (i < iters) {{ acc = acc + m[\"b\"] + m[\"c\"]; if (Map.has(m, \"d\")) {{ acc = acc + 1000 + m[\"d\"]; }}\n\
             if (i % 100 == 99) {{ m[\"b\"] = i; }} if (i == 1500) {{ m[\"d\"] = 5; }} i = i + 1; }}"
        ),
        3000,
    );
    // Sixteen after each write, then the reads find the sealed copy.
    let slow = crate::jit::handles::take_slow_calls();
    assert!(slow < 1000, "{slow} of 10,500 reads were slow");
}

#[test]
fn small_maps_left_by_a_throw_or_merged_with_themselves_are_given_back() {
    let f = "class BadError implements Error { constructor(public string message) {} }\n\
        function t(int n): int throws BadError { Map<string, int> m = [\"b\" => n, \"k{n}\" => 4]; if (n % 3 == 0) { throw new BadError(\"no\"); } return Map.size(m); }\n";
    let (_, held) = native_and_held(
        f,
        "while (i < iters) { Map<string, int> m = [\"b\" => i, \"k{i}\" => 4]; Map<string, int> u = Map.merge(m, m); Map<string, int> v = Map.union(m, m);\n\
         acc = acc + Map.size(u) + v[\"b\"] % 5; try { acc = acc + t(i); } catch (BadError e) { acc = acc + 50 + m[\"b\"] % 3; } i = i + 1; }",
        6000,
    );
    assert_eq!(held, 0);
}

#[test]
fn a_large_merge_of_new_keys_can_be_written_in_every_round() {
    // No room is left for a sealed map after some of them, and its keys are new, so it is none of the tables either.
    let (_, held) = native_and_held(
        "",
        "Map<string, int> a = [\"a\" => 1, \"b\" => 2, \"c\" => 3, \"d\" => 4, \"e\" => 5, \"f\" => 6, \"g\" => 7];\n\
         while (i < iters) { Map<string, int> m = [\"x{i}\" => i, \"y{i}\" => 2, \"b\" => 9]; mutable Map<string, int> u = Map.merge(a, m);\n\
         u[\"b\"] = u[\"b\"] + i; u[\"z{i}\"] = 1; acc = acc + Map.size(u) * 100 + u[\"b\"] % 7 + u[\"x{i}\"] % 5 + a[\"b\"]; i = i + 1; }",
        3000,
    );
    assert_eq!(held, 0);
}

#[test]
fn a_small_map_can_be_walked_when_lists_have_filled_the_arena() {
    stays_native(
        &format!(
            "{FILL} Map<string, int> m = [\"b\" => 3, \"c\" => 4]; mutable int j = 0;\n\
             while (j < 6000) {{ List<int> xs = [j, 1, 2]; acc = acc + xs[j % 3]; j = j + 1; }}\n\
             while (i < iters) {{ Map<string, int> d = Map.map(m, function(int v) => v * 2);\n\
             acc = acc + d[\"c\"] + i % 3; i = i + 1; }}"
        ),
        100,
    );
}

#[test]
fn a_large_merge_of_new_keys_can_be_walked_as_long_as_before() {
    let f = "function work(int n): int { Map<string, int> a = [\"a\" => 1, \"b\" => 2, \"c\" => 3, \"d\" => 4, \"e\" => 5, \"f\" => 6, \"g\" => 7];\n\
        mutable int t = 0; mutable int k = 0; while (k < n) { Map<string, int> m = [\"x{k}\" => k, \"y{k}\" => 2, \"z{k}\" => 9]; Map<string, int> u = Map.merge(a, m);\n\
        Map<string, int> d = Map.map(u, function(int v) => v + 1); List<Map<string, int>> l = [u, a]; t = t + d[\"b\"] + l[k % 2][\"c\"]; k = k + 1; } return t; }\n";
    let (_, held) = native_and_held(
        f,
        "while (i < iters) { acc = acc + work(100); i = i + 1; }",
        1,
    );
    assert_eq!(held, 0);
}

#[test]
fn a_map_that_is_written_can_give_its_keys_and_be_merged() {
    stays_native(
        &format!(
            "{FILL} mutable Map<string, int> m = [\"b\" => 0, \"c\" => 4];\n\
             while (i < iters) {{ m[\"b\"] = m[\"b\"] + 1; m[\"k{{i % 4}}\"] = i; List<string> ks = Map.keys(m); List<int> vs = Map.values(m);\n\
             Map<string, int> u = Map.merge(m, [\"b\" => 1, \"q\" => 2]); Map<string, int> w = Map.union(m, [\"b\" => 1, \"q\" => 2]);\n\
             acc = acc + String.length(ks[i % List.length(ks)]) + vs[i % List.length(vs)] % 7 + Map.size(u) + u[\"b\"] + w[\"b\"] % 9; i = i + 1; }}"
        ),
        4000,
    );
}
