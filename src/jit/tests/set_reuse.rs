//! A set's arena block is given back when nothing names the set any more, so a loop that builds sets
//! runs to its end in native code. Two things are proven for each shape: the output is the oracle's (a
//! block reused too early changes it), and the native run never stopped half way (`redos == 0`: a full
//! arena repeats the whole call on the VM, which no output shows).

use super::*;

/// Runs `body` as `bench` for `iters` rounds: the oracle's output, with no native run given back.
fn runs_native_to_the_end(body: &str, iters: usize) -> String {
    let src = format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         import Core.Output;\nimport Core.Set;\n\
         function bench(int iters): int {{\n mutable int acc = 0;\n mutable int i = 0;\n{body}\n return acc;\n}}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
         Output.printLine(\"{{bench({iters})}}\"); }}"
    );
    let oracle = crate::cli::cmd_treewalk(&src).expect("oracle runs");
    let program = compile_source(&src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("native run ok");
    assert_eq!(native, oracle, "native output must be the oracle's");
    let cache = cache.borrow();
    assert_eq!(cache.redos, 0, "the native run was repeated on the VM");
    assert!(cache.hits > 0, "bench must run natively");
    native
}

#[test]
fn a_loop_that_builds_a_set_each_round_never_fills_the_arena() {
    runs_native_to_the_end(
        "while (i < iters) { Set<int> s = Set.of([i, i + 1, i + 2, i + 3]); acc = acc + Set.size(s); i = i + 1; }",
        6000,
    );
}

#[test]
fn a_set_used_only_as_a_receiver_is_given_back() {
    runs_native_to_the_end(
        "while (i < iters) { if (Set.contains(Set.of([i, 7, i * 2]), 14)) { acc = acc + i; } i = i + 1; }",
        6000,
    );
}

#[test]
fn set_operations_on_new_sets_answer_for_the_sets_of_this_round() {
    // The blocks of last round's sets are the blocks of this round's.
    runs_native_to_the_end(
        "while (i < iters) { Set<int> a = Set.of([i, i % 5, 3, 4]); Set<int> b = Set.of([i % 7, 4, i % 3, 0 - i]);\n\
         acc = acc + Set.size(Set.union(a, b)) * 100 + Set.size(Set.difference(a, b)) * 10 + Set.size(Set.intersection(a, b)); i = i + 1; }",
        6000,
    );
}

#[test]
fn the_same_operation_three_times_in_a_round_keeps_answering_for_this_round() {
    runs_native_to_the_end(
        "while (i < iters) { Set<int> a = Set.of([i, i % 5, 3]); Set<int> b = Set.of([i % 7, 4]);\n\
         acc = acc + Set.size(Set.union(a, b)) + Set.size(Set.union(a, b)) * 10 + Set.size(Set.union(a, b)) * 100; i = i + 1; }",
        6000,
    );
}

#[test]
fn a_set_kept_in_a_list_outlives_the_local_it_came_from() {
    runs_native_to_the_end(
        "Set<int> a = Set.of([1, 2, 3]);\n\
         mutable Set<int> b = Set.of([4, 5]);\n\
         List<Set<int>> kept = [a, b, Set.of([6])];\n\
         b = Set.of([9, 10, 11, 12]);\n\
         while (i < iters) { Set<int> s = Set.of([i, i + 1]);\n\
         acc = acc + Set.size(kept[i % 3]) + Set.size(s); if (Set.contains(kept[1], 5)) { acc = acc + 100; }\n\
         if (Set.contains(kept[1], i)) { acc = acc + 1000; } i = i + 1; }",
        6000,
    );
}

#[test]
fn a_set_that_replaces_itself_each_round_keeps_its_own_elements() {
    runs_native_to_the_end(
        "mutable Set<int> s = Set.of([0]);\n\
         while (i < iters) { s = Set.union(s, Set.of([i % 90, i % 40]));\n\
         if (i % 200 == 199) { s = Set.of([i]); } acc = acc + Set.size(s); if (Set.contains(s, 39)) { acc = acc + 1000; } i = i + 1; }",
        6000,
    );
}

#[test]
fn equal_elements_count_once_and_zero_and_negative_elements_are_found() {
    let out = runs_native_to_the_end(
        "while (i < iters) { Set<int> s = Set.of([0, 0, 0 - i, i, i]); acc = acc + Set.size(s);\n\
         if (Set.contains(s, 0)) { acc = acc + 10; } if (Set.contains(s, 0 - 3)) { acc = acc + 100; } i = i + 1; }",
        4,
    );
    // Sizes 1, 3, 3, 3; zero in all four; -3 in the last.
    assert_eq!(out.trim(), "150");
}

#[test]
fn a_second_call_does_not_build_on_blocks_the_first_one_freed() {
    // The context is kept between calls: what the first call freed is not free space for the second.
    let src = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\nimport Core.List;\nimport Core.Set;\n\
        function bench(int from): int {\n mutable int acc = 0;\n mutable int i = from;\n\
          while (i < from + 40) {\n\
            Set<int> a = Set.of([i, i + 1]);\n Set<int> b = Set.of([i, i + 1, i + 2]);\n\
            List<int> xs = [i + 7, i + 8, i + 9];\n\
            Set<int> c = Set.of([i + 3, i + 4]);\n\
            if (Set.contains(a, i + 1)) { acc = acc + 1; }\n\
            if (Set.contains(b, i + 2)) { acc = acc + 10; }\n\
            if (Set.contains(c, i + 4)) { acc = acc + 100; }\n\
            acc = acc + xs[1]; i = i + 1;\n\
          }\n return acc;\n}\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(0)} {bench(5)} {bench(90)} {bench(3)}\"); }";
    let program = compile_source(src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("native run ok");
    assert_eq!(native, crate::cli::cmd_treewalk(src).expect("oracle runs"));
    assert_eq!((cache.borrow().hits, cache.borrow().redos), (4, 0));
}

#[test]
fn a_loop_that_builds_a_list_of_sets_each_round_gives_all_of_it_back() {
    runs_native_to_the_end(
        "Set<int> a = Set.of([1, 2, 3, 4, 5, 6, 7, 8]);\n Set<int> b = Set.of([11, 12, 13, 14, 15, 16, 17, 18]);\n\
         while (i < iters) { List<Set<int>> t = [Set.of([i, i + 1]), Set.union(a, b), a];\n\
         acc = acc + Set.size(t[i % 3]) + Set.size(a); if (Set.contains(t[0], i)) { acc = acc + 100; } i = i + 1; }",
        6000,
    );
}

#[test]
fn an_element_outlives_the_list_it_was_read_from() {
    runs_native_to_the_end(
        "mutable Set<int> last = Set.of([0]);\n\
         while (i < iters) { List<Set<int>> t = [Set.of([i, 5]), Set.of([i, 6, 7])];\n\
         last = t[i % 2]; List<Set<int>> u = [Set.of([90, 91]), Set.of([92, 93, 94])];\n\
         acc = acc + Set.size(last) + Set.size(u[0]); if (Set.contains(last, i)) { acc = acc + 100; } i = i + 1; }",
        6000,
    );
}

#[test]
fn a_set_named_twice_lives_until_the_last_name_is_gone() {
    // `c` is the outer set until `b` is stored in it; `b`'s own scope ends first.
    runs_native_to_the_end(
        "while (i < iters) { Set<int> a = Set.of([1]); mutable Set<int> c = a;\n\
         if (i % 2 == 0) { Set<int> b = Set.of([i, i + 1, i + 2]); c = b; }\n\
         Set<int> d = Set.of([90, 91, 92]);\n\
         if (Set.contains(c, i + 2)) { acc = acc + 1; } acc = acc + Set.size(c) * 10 + Set.size(d) + Set.size(a); i = i + 1; }",
        6000,
    );
}

#[test]
fn a_match_that_yields_an_existing_set_stays_native() {
    runs_native_to_the_end(
        "Set<int> a = Set.of([1, 2]);\n Set<int> b = Set.of([3, 4, 5]);\n\
         while (i < iters) { Set<int> c = match (i % 2) { 0 => a, default => b };\n\
         Set<int> d = Set.of([i, i + 1, i + 2]); acc = acc + Set.size(c) * 10 + Set.size(d); if (Set.contains(a, 2)) { acc = acc + 1; } i = i + 1; }",
        6000,
    );
}

#[test]
fn an_operation_gives_back_the_sets_only_it_was_given() {
    // Either side, or both, is a set no local names.
    runs_native_to_the_end(
        "while (i < iters) { Set<int> a = Set.of([i, 3]);\n\
         acc = acc + Set.size(Set.union(Set.union(a, Set.of([4, i + 1])), a)) * 100\n\
         + Set.size(Set.difference(a, Set.of([3, i + 9]))) * 10 + Set.size(Set.intersection(Set.of([i, 5]), Set.of([5, i]))); i = i + 1; }",
        6000,
    );
}

#[test]
fn a_choice_between_two_sets_can_be_asked_without_a_name() {
    runs_native_to_the_end(
        "Set<int> a = Set.of([1, 2]);\n Set<int> b = Set.of([3, 4, 5]);\n\
         while (i < iters) { acc = acc + Set.size(match (i % 2) { 0 => a, default => b });\n\
         if (Set.contains(match (i % 3) { 0 => b, default => Set.of([i, 4]) }, 4)) { acc = acc + 10; } i = i + 1; }",
        12000,
    );
}

#[test]
fn a_set_copied_to_another_local_is_not_freed_under_it() {
    // Two names of one set: whichever tier runs it, the answer is the oracle's.
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\nimport Core.Set;\n\
        function bench(int iters): int {\n mutable int acc = 0;\n mutable int i = 0;\n\
          while (i < iters) {\n\
            mutable Set<int> c = Set.of([1]);\n\
            if (i % 2 == 0) { Set<int> b = Set.of([i, i + 1, i + 2]); c = b; }\n\
            Set<int> d = Set.of([90, 91, 92]);\n\
            if (Set.contains(c, i + 2)) { acc = acc + 1; }\n\
            acc = acc + Set.size(c) * 10 + Set.size(d); i = i + 1;\n\
          }\n return acc;\n}\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(50)}\"); }";
    assert_eq!(
        crate::cli::cmd_run(SRC).expect("runs"),
        crate::cli::cmd_treewalk(SRC).expect("oracle runs")
    );
}

/// Runs `src` with `chk` (throws on every third number) in scope, as `runs_native_to_the_end` does.
const THROWS: &str = "class BadError implements Error { constructor(public string message) {} }\n\
    function chk(int n): int throws BadError { if (n % 3 == 0) { throw new BadError(\"bad\"); } return n; }\n";

fn throwing_loop_is_the_oracles(body: &str, iters: usize) {
    let (redos, hits) = throwing_source_is_the_oracles("", body, iters);
    assert_eq!(redos, 0, "the native run was repeated");
    assert!(hits > 0, "bench must run natively");
}

/// The output is the oracle's; returns how often a native run was repeated and how many ran.
fn throwing_source_is_the_oracles(functions: &str, body: &str, iters: usize) -> (u64, u64) {
    let src = format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         import Core.Output;\nimport Core.List;\nimport Core.Set;\nimport Core.Error;\n{THROWS}{functions}\
         function bench(int iters): int {{\n mutable int acc = 0;\n mutable int i = 0;\n{body}\n return acc;\n}}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{bench({iters})}}\"); }}"
    );
    let program = compile_source(&src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("native run ok");
    assert_eq!(native, crate::cli::cmd_treewalk(&src).expect("oracle runs"));
    let cache = cache.borrow();
    (cache.redos, cache.hits)
}

/// An empty list and a list of sets are two kinds of word, so this function is left to the VM; the release
/// helper's own test covers an empty list's word.
#[test]
fn a_throw_past_an_emptied_list_of_sets_frees_nobody_elses_set() {
    throwing_source_is_the_oracles(
        "",
        "while (i < iters) { mutable Set<int> keep = Set.of([0]); mutable List<Set<int>> t = [Set.of([i])];\n\
         try { t = new List<Set<int>>(); keep = Set.of([i, i + 1, i + 2]); acc = acc + chk(i); t = [Set.of([i, 5])]; }\n\
         catch (BadError e) { acc = acc + 1000; }\n\
         List<Set<int>> kept = [keep]; t = [Set.of([i, 5])]; keep = Set.of([50, 51, 52]); Set<int> z = Set.of([90, 91, 92]);\n\
         if (Set.contains(kept[0], i + 2)) { acc = acc + 100000; } acc = acc + Set.size(z) + Set.size(keep) + Set.size(t[0]); i = i + 1; }",
        6000,
    );
}

#[test]
fn a_throw_while_a_set_is_in_use_gives_it_back() {
    throwing_loop_is_the_oracles(
        "Set<int> a = Set.of([1, 2, 4, 5, 7]);\n\
         while (i < iters) { try { Set<int> c = a; Set<int> d = Set.union(c, Set.of([i, i + 1]));\n\
         if (Set.contains(d, chk(i))) { acc = acc + 1; } if (Set.contains(Set.of([chk(i + 1), 3]), 3)) { acc = acc + 10; } acc = acc + Set.size(d); }\n\
         catch (BadError e) { acc = acc + 1000 + Set.size(a); } i = i + 1; }",
        6000,
    );
}

#[test]
fn a_function_gives_its_sets_back_when_it_returns() {
    // Sets alive in `f` at each of its returns, and a list of sets at one.
    let f = "function f(int n): int { Set<int> s = Set.of([n, n + 1, n + 2]);\n\
        if (n % 3 == 0) { return Set.size(s); } List<Set<int>> t = [s, Set.of([n])];\n\
        if (n % 3 == 1) { return Set.size(t[1]) + 10; } return Set.size(Set.union(s, t[1])) + 100; }\n";
    let (redos, hits) = throwing_source_is_the_oracles(
        f,
        "while (i < iters) { acc = acc + f(i); i = i + 1; }",
        12000,
    );
    assert_eq!(redos, 0, "the native run was repeated");
    assert!(hits > 0, "bench must run natively");
}

#[test]
fn a_throw_that_leaves_a_function_gives_its_sets_back() {
    let f = "function f(int n): int throws BadError { Set<int> s = Set.of([n, n + 1, n + 2]);\n\
        List<Set<int>> t = [s, Set.of([n])]; int k = chk(n)?; return k + Set.size(t[1]) + Set.size(s); }\n";
    let (redos, hits) = throwing_source_is_the_oracles(
        f,
        "while (i < iters) { try { acc = acc + f(i * 3) + f(i); } catch (BadError e) { acc = acc + 1000; } i = i + 1; }",
        12000,
    );
    assert_eq!(redos, 0, "the native run was repeated");
    assert!(hits > 0, "bench must run natively");
}

#[test]
fn list_literals_leave_room_for_the_first_set_of_a_size() {
    runs_native_to_the_end(
        "Set<int> q = Set.of([1]);\n\
         while (i < iters) { List<int> xs = [i, i + 1, i + 2]; if (Set.contains(q, i)) { acc = acc + xs[1]; } i = i + 1; }\n\
         Set<int> s = Set.of([1, 2, 3, 4, 5]); acc = acc + Set.size(s);",
        6000,
    );
}

#[test]
fn a_set_larger_than_the_arena_still_answers_like_the_oracle() {
    // More than a block can hold: the native run stops and the VM gives the answer.
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\nimport Core.Set;\n\
        function bench(int iters): int {\n mutable int i = 0;\n mutable Set<int> s = Set.of([0]);\n\
          while (i < iters) { s = Set.union(s, Set.of([i * 2, i * 2 + 1])); i = i + 1; }\n return Set.size(s);\n}\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(2600)}\"); }";
    let program = compile_source(SRC);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let out = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("runs");
    assert_eq!(out.trim(), "5200");
    assert_eq!(cache.borrow().redos, 1, "the native run must have stopped");
}
