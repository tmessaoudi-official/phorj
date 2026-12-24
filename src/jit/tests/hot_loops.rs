//! A loop compiled on its own (`src/jit/loops.rs`, PERF-JIT-LEAVES): in `main`, or beside a call the
//! JIT does not take. Each test compares the tree-walker, the VM and the VM with the JIT, and counts
//! the native runs: a decline is silent and only slow.

use super::*;

/// How native code took part in a run: (loops run to their end, loops given back).
type Runs = (u64, u64);

/// The output, or the fault, every engine agrees on, and how the loops ran.
fn agreed(src: &str) -> (Result<String, String>, Runs) {
    let fault = |e: crate::diagnostic::Diagnostic| e.message;
    let walker = crate::cli::cmd_treewalk(src).map_err(|e| e.to_string());
    let program = compile_source(src);
    let vm = crate::vm::Vm::new(&program).run().map_err(fault);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let jit = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .map_err(fault);
    assert_eq!(jit, vm, "with the JIT and without it");
    match (&walker, &vm) {
        (Ok(a), Ok(b)) => assert_eq!(a, b, "tree-walker and VM"),
        (Err(a), Err(b)) => assert!(a.contains(b.as_str()), "tree-walker `{a}`, VM `{b}`"),
        _ => panic!("tree-walker {walker:?}, VM {vm:?}"),
    }
    let cache = cache.borrow();
    (vm, (cache.loop_runs, cache.loop_redos))
}

fn program(imports: &[&str], functions: &str, main: &str) -> String {
    let mut s = String::from(
        "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n",
    );
    for i in imports {
        s.push_str(&format!("import Core.{i};\n"));
    }
    format!("{s}{functions}\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{main}\n}}\n")
}

const UP_TO: &str = "function upTo(int n): List<int> { mutable List<int> xs = new List<int>(); \
    for (int i in 0..n) { xs = List.append(xs, i); } return xs; }";

/// Every form of loop, in `main`, with every kind of local it may assign.
#[test]
fn a_loop_in_main_runs_natively() {
    for (what, body, want) in [
        (
            "while",
            "mutable int i = 0; mutable int sum = 0; mutable float f = 0.5; mutable bool odd = false; \
             while (i < 20000) { sum = sum + i % 7; f = f + 0.25; odd = !odd; i = i + 1; } \
             Output.printLine(\"{i} {sum} {f} {odd}\");",
            "20000 59997 5000.5 false\n",
        ),
        (
            "do while",
            "mutable int i = 0; do { i = i + 3; } while (i < 20000); Output.printLine(\"{i}\");",
            "20001\n",
        ),
        (
            "range",
            "mutable int sum = 0; for (int i in 0..20000) { sum = sum + i; } \
             for (int i in 1..=20000) { sum = sum - i; } Output.printLine(\"{sum}\");",
            "-20000\n",
        ),
        (
            "break and continue",
            "mutable int i = 0; mutable int hits = 0; \
             while (true) { i = i + 1; if (i % 3 == 0) { continue; } if (i > 15000) { break; } hits = hits + 1; } \
             Output.printLine(\"{i} {hits}\");",
            "15001 10000\n",
        ),
        (
            "a loop in a loop",
            "mutable int i = 0; mutable int sum = 0; \
             while (i < 200) { mutable int j = 0; while (j < 100) { sum = sum + i * j; j = j + 1; } i = i + 1; } \
             Output.printLine(\"{sum}\");",
            "98505000\n",
        ),
    ] {
        let (out, (runs, redos)) = agreed(&program(&[], "", body));
        assert_eq!(out.as_deref(), Ok(want), "{what}");
        assert!(runs > 0, "{what}: the loop stayed on the VM");
        assert_eq!(redos, 0, "{what}: a run was given back");
    }
}

/// The lists and strings a loop reads come from the frame; the string it grows goes back there.
#[test]
fn a_loop_in_main_reads_lists_and_grows_a_string() {
    let body = "List<int> xs = [4, -7, 9, 1]; List<string> names = [\"a\", \"é\", \"a name longer than twenty-two bytes\"]; \
        mutable int i = 0; mutable int sum = 0; mutable string s = \"start of a string that is long\"; string kept = s; \
        while (i < 9000) { sum = sum + xs[i % 4]; if (i % 1000 == 0) { s = s + names[i % 3] + \"{i};\"; } i = i + 1; } \
        Output.printLine(\"{sum} {s}\"); Output.printLine(kept); \
        mutable int all = 0; List<int> many = upTo(9000); \
        for (int x in many) { all = all + x; } \
        for (string n in names) { all = all + String.length(n); } \
        mutable int found = 0; \
        for (int k in 0..9000) { if (List.contains(xs, k)) { found = found + 1; } } \
        Output.printLine(\"{all} {found} {List.length(many)} {xs[0]}\");";
    let (out, (runs, redos)) = agreed(&program(&["List", "String"], UP_TO, body));
    let out = out.expect("no fault");
    assert!(out.starts_with("15750 start of a string that is longa0;é1000;"));
    assert!(out.contains("\nstart of a string that is long\n"), "{out}");
    assert_eq!((runs, redos), (3, 0), "native runs, runs given back");
}

/// A call that may throw, or that writes, keeps its function on the VM but not the loop beside it.
#[test]
fn a_loop_beside_a_fallible_call_runs_natively() {
    let functions = "class BadError implements Error { constructor(public string message) {} }\n\
        function risky(int n): int throws BadError { if (n < 0) { throw new BadError(\"negative\"); } return n; }\n\
        function work(int n): int throws BadError { int start = risky(n)?; Output.printLine(\"work {start}\"); \
          mutable int acc = start; mutable int i = 0; \
          while (i < 9000) { acc = acc + i % 5; i = i + 1; } return acc; }";
    let main = "try { Output.printLine(\"{work(1)}\"); Output.printLine(\"{work(-1)}\"); } \
                catch (BadError e) { Output.printLine(e.message); }";
    let (out, (runs, redos)) = agreed(&program(&["Runtime.Error"], functions, main));
    assert_eq!(out.as_deref(), Ok("work 1\n18001\nnegative\n"));
    assert_eq!((runs, redos), (1, 0));
}

/// A fault inside the loop comes from the VM, with what was printed before it, and the loop is not
/// tried again.
#[test]
fn a_fault_in_a_native_loop_is_the_vm_s_fault() {
    for (what, step, fault) in [
        (
            "overflow",
            "sum = sum + 200000000000 * i;",
            "integer overflow",
        ),
        (
            "division",
            "sum = sum + 100 / (15000 - i);",
            "division by zero",
        ),
        (
            "index",
            "sum = sum + xs[i / 5000];",
            "list index out of range",
        ),
    ] {
        let body = format!(
            "Output.printLine(\"before\"); List<int> xs = [1, 2, 3]; \
             mutable int i = 0; mutable int sum = 0; \
             while (i < 20000) {{ {step} i = i + 1; }} Output.printLine(\"{{sum}} {{xs[0]}}\");"
        );
        let (out, (runs, redos)) = agreed(&program(&[], "", &body));
        let err = out.expect_err(what);
        assert!(err.contains(fault), "{what}: {err}");
        assert_eq!((runs, redos), (0, 1), "{what}");
    }
}

/// The call depth a loop starts from counts: the deepest call that fits still runs, one more is the
/// VM's fault.
#[test]
fn a_native_loop_starts_at_the_depth_of_its_frame() {
    let max = crate::limits::MAX_CALL_DEPTH;
    // `main`, then eleven frames of `down`; the loop is in the last one.
    for (levels, fits) in [(max - 13, true), (max - 12, false)] {
        let functions = format!(
            "function deep(int n): int {{ if (n == 0) {{ return 0; }} return 1 + deep(n - 1); }} \
             function down(int k): int {{ if (k > 0) {{ return down(k - 1); }} Output.printLine(\"go\"); \
             mutable int i = 0; mutable int sum = 0; \
             while (i < 5000) {{ if (i == 4500) {{ sum = sum + deep({levels}); }} i = i + 1; }} return sum; }}"
        );
        let body = "Output.printLine(\"{down(10)}\");";
        let (out, (runs, redos)) = agreed(&program(&[], &functions, body));
        assert_eq!(out.is_ok(), fits, "{levels}: {out:?}");
        assert_eq!(
            (runs, redos),
            if fits { (1, 0) } else { (0, 1) },
            "{levels}"
        );
    }
}

/// A loop that is entered many times keeps its results apart, and one that meets other types than it
/// was compiled for stays on the VM.
#[test]
fn a_native_loop_is_entered_again() {
    let functions = "function total(List<int> xs, int n): int { Output.print(\".\"); \
          mutable int sum = 0; mutable int i = 0; \
          while (i < n) { if (List.contains(xs, i % 10)) { sum = sum + 1; } i = i + 1; } return sum; }";
    let main = "for (int r in 1..=3) { Output.printLine(\"{total([1, 2], 5000 + r)}\"); } \
                Output.printLine(\"{total(new List<int>(), 5000)}\"); Output.printLine(\"{total([3], 5000)}\");";
    let (out, (runs, redos)) = agreed(&program(&["List"], functions, main));
    assert_eq!(out.as_deref(), Ok(".1000\n.1001\n.1002\n.0\n.500\n"));
    assert_eq!((runs, redos), (3, 1));
}

/// Native code holds no list once a loop is over: the next append writes in place.
#[test]
fn a_native_loop_leaves_a_list_with_one_owner() {
    let body = "mutable List<int> xs = upTo(1000); mutable int i = 0; mutable int sum = 0; \
        while (i < 9000) { sum = sum + xs[i % 1000]; i = i + 1; } \
        for (int k in 0..500) { xs = List.append(xs, k); } \
        mutable List<string> names = List.fill(\"name\", 1000); i = 0; \
        while (i < 9000) { sum = sum + String.length(names[i % 1000]); i = i + 1; } \
        for (int k in 0..500) { names = List.append(names, \"k\"); } \
        Output.printLine(\"{sum} {List.length(xs)} {List.length(names)}\");";
    let program = compile_source(&program(&["List", "String"], UP_TO, body));
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let start = crate::value::copied();
    let out = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("no fault");
    let copied = crate::value::copied() - start;
    assert_eq!(out, "4531500 1500 1500\n");
    assert_eq!(cache.borrow().loop_runs, 2);
    assert!(copied < 100, "the appends copied {copied} elements");
}
