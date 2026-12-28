//! `Set.difference` and `Set.union` in compiled code: both bench shapes run natively (`hits>0`); both
//! operations on one pair; a result asked by `Set.contains` and given to the next operation; disjoint,
//! subset and empty results. What is given back, and when, is `set_reuse.rs`.

use super::*;

fn assert_jit_hits(src: &str, label: &str) -> String {
    let jit_out = crate::cli::cmd_run(src).expect("jit-wired run ok");
    let oracle = crate::cli::cmd_treewalk(src).expect("interpreter oracle ok");
    assert_eq!(jit_out, oracle, "{label}: jit output must match the oracle");
    let program = compile_source(src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let manual = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("manual jit-wired run ok");
    assert_eq!(manual, oracle, "{label}: manual jit output must match");
    assert!(
        cache.borrow().hits > 0,
        "{label}: must actually hit the JIT — else the perf flip is unproven"
    );
    jit_out
}

#[test]
fn phg_run_hook_hits_the_jit_on_the_setdifference_vertical() {
    // The exact `bench/micro/setdifference_repeat.phg` shape: constant `a`, rotating `bs[i % 4]`
    // (a SetList index), the survivor CARDINALITY folds into the checksum.
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\n\
        import Core.List;\n\
        import Core.Set;\n\
        function bench(int iters): int {\n\
          Set<int> a = Set.of([1, 2, 3, 4, 5, 6, 7, 8]);\n\
          List<Set<int>> bs = [\n\
            Set.of([3, 4, 5, 6, 7, 8, 9, 10]),\n\
            Set.of([9, 10, 11, 12]),\n\
            Set.of([1, 2, 3, 4]),\n\
            Set.of([13, 14, 15, 16, 17])\n\
          ];\n\
          mutable int acc = 0;\n\
          mutable int i = 0;\n\
          while (i < iters) {\n\
            Set<int> b = bs[i % 4];\n\
            acc = acc + Set.size(Set.difference(a, b));\n\
            i = i + 1;\n\
          }\n\
          return acc;\n\
        }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(1600)}\"); }";
    assert_jit_hits(SRC, "setdifference vertical");
}

#[test]
fn phg_run_hook_hits_the_jit_on_the_setunion_vertical() {
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\n\
        import Core.List;\n\
        import Core.Set;\n\
        function bench(int iters): int {\n\
          Set<int> a = Set.of([1, 2, 3, 4, 5, 6, 7, 8]);\n\
          List<Set<int>> bs = [\n\
            Set.of([3, 4, 5, 6, 7, 8, 9, 10]),\n\
            Set.of([9, 10, 11, 12]),\n\
            Set.of([1, 2, 3, 4]),\n\
            Set.of([13, 14, 15, 16, 17])\n\
          ];\n\
          mutable int acc = 0;\n\
          mutable int i = 0;\n\
          while (i < iters) {\n\
            Set<int> b = bs[i % 4];\n\
            acc = acc + Set.size(Set.union(a, b));\n\
            i = i + 1;\n\
          }\n\
          return acc;\n\
        }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(1600)}\"); }";
    assert_jit_hits(SRC, "setunion vertical");
}

#[test]
fn jit_set_ops_same_pair_both_ops_never_alias() {
    // Both on the same pair in one loop: neither may answer for the other (2 elements against 12).
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\n\
        import Core.Set;\n\
        function bench(int iters): int {\n\
          Set<int> a = Set.of([1, 2, 3, 4, 5, 6, 7, 8]);\n\
          Set<int> b = Set.of([3, 4, 5, 6, 7, 8, 9, 10]);\n\
          mutable int acc = 0;\n\
          mutable int i = 0;\n\
          while (i < iters) {\n\
            acc = acc + Set.size(Set.difference(a, b)) * 100 + Set.size(Set.union(a, b));\n\
            i = i + 1;\n\
          }\n\
          return acc;\n\
        }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(700)}\"); }";
    assert_jit_hits(SRC, "set ops no-alias");
}

#[test]
fn jit_set_op_results_answer_contains_and_chain() {
    // A result is a set like any other: `Set.contains` probes it, and the next operation takes it.
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\n\
        import Core.Set;\n\
        function bench(int iters): int {\n\
          Set<int> a = Set.of([1, 2, 3]);\n\
          Set<int> b = Set.of([3, 4, 5]);\n\
          Set<int> c = Set.of([5, 6]);\n\
          mutable int acc = 0;\n\
          mutable int i = 0;\n\
          while (i < iters) {\n\
            Set<int> u = Set.union(a, b);\n\
            Set<int> d = Set.difference(u, c);\n\
            if (Set.contains(d, 4)) {\n\
              acc = acc + 10;\n\
            }\n\
            if (Set.contains(d, 5)) {\n\
              acc = acc + 1000;\n\
            }\n\
            acc = acc + Set.size(d);\n\
            i = i + 1;\n\
          }\n\
          return acc;\n\
        }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(700)}\"); }";
    assert_jit_hits(SRC, "set ops contains/chain");
}

#[test]
fn jit_set_difference_disjoint_subset_and_empty_results() {
    // Edges: b ⊇ a (empty difference), disjoint (full difference), and union with a subset.
    const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
        import Core.Output;\n\
        import Core.Set;\n\
        function bench(int iters): int {\n\
          Set<int> a = Set.of([1, 2, 3]);\n\
          Set<int> superset = Set.of([1, 2, 3, 4]);\n\
          Set<int> disjoint = Set.of([7, 8]);\n\
          mutable int acc = 0;\n\
          mutable int i = 0;\n\
          while (i < iters) {\n\
            acc = acc + Set.size(Set.difference(a, superset)) * 10000;\n\
            acc = acc + Set.size(Set.difference(a, disjoint)) * 100;\n\
            acc = acc + Set.size(Set.union(a, superset));\n\
            i = i + 1;\n\
          }\n\
          return acc;\n\
        }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{bench(700)}\"); }";
    assert_jit_hits(SRC, "set ops edges");
}
