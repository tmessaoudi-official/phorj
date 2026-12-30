//! No table of a running program grows without a request that is large enough (DEC-778).
//!
//! A flat charge for each round of a loop does not cover the one step in which a table doubles. This file's
//! allocator looks at every large block a program takes and names the code that did not ask
//! `phorj::value::alloc` for as much at once.
#![cfg(debug_assertions)] // a release build does not keep its requests

use phorj::cli::{cmd_run_exit, cmd_treewalk_exit};
use phorj::value::alloc;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

struct Watching;

/// A block this large grows with the data of the program.
const LARGE: usize = 64 << 10;

static ON: AtomicBool = AtomicBool::new(false);
static UNASKED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

fn took(bytes: usize) {
    if bytes < LARGE || !ON.load(Relaxed) || INSIDE.replace(true) {
        return;
    }
    let mut covered = true;
    alloc::requested(|asked| {
        covered = asked >= bytes;
        asked.saturating_sub(bytes)
    });
    if !covered {
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let lines = trace.lines().filter_map(|l| l.trim().strip_prefix("at ./"));
        let ours: Vec<&str> = lines.filter(|l| l.starts_with("src/")).take(5).collect();
        // Not the running program: its source, its bytecode and its native code are made here.
        let made = |at: &&str| MAKING.iter().any(|m| at.starts_with(m));
        if !ours.iter().take(2).any(made) && !building(&trace) {
            UNASKED.lock().unwrap().insert(ours.join(" < "));
        }
    }
    INSIDE.set(false);
}

/// A pattern is compiled in many blocks under one request for all of them (`tests/native_memory.rs` adds them up).
fn building(trace: &str) -> bool {
    ["build_one_string", "fancy_regex::compile"]
        .iter()
        .any(|f| trace.contains(f))
}

const MAKING: [&str; 11] = [
    "src/ast/",
    "src/checker/",
    "src/cli/",
    "src/compiler/",
    "src/jit/analyze/",
    "src/jit/compile/",
    "src/lexer",
    "src/native/registry_modules.rs",
    "src/native/mod.rs",
    "src/parser/",
    "src/tokenizer/",
];

unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        took(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if size >= LARGE {
            took(size.saturating_sub(l.size()));
        }
        unsafe { System.realloc(p, l, size) }
    }
}

#[global_allocator]
static WATCHING: Watching = Watching;

/// Imports, the body of `main`, and what stands beside it.
const PROGRAMS: &[(&str, &str, &str)] = &[
    (
        "Core.List",
        "mutable List<int> xs = [0];\nfor (int i in 0..N) { xs = List.append(xs, i); }\nOutput.printLine(\"{List.length(xs)}\");",
        "",
    ),
    (
        "Core.List",
        "Output.printLine(\"{List.length(grow(N))}\");",
        "function grow(int n): List<int> {\nmutable List<int> xs = [0];\nfor (int i in 0..n) { xs = List.append(xs, i); }\nreturn xs;\n}",
    ),
    (
        "Core.List,Core.String",
        "Output.printLine(\"{grow(String.repeat(\"a\", 60), N)}\");",
        "function grow(string x, int n): int {\nmutable List<string> xs = [x];\nfor (int i in 0..n) { xs = List.append(xs, \"{x}{i}\"); }\nreturn List.length(xs);\n}",
    ),
    (
        "Core.List",
        "mutable List<string> xs = [\"\"];\nfor (int i in 0..N) { xs = List.append(xs, \"a longer text than fits inline {i}\"); }\nOutput.printLine(\"{List.length(xs)}\");",
        "",
    ),
    (
        "Core.Map",
        "mutable Map<int, int> m = new Map<int, int>();\nfor (int i in 0..N) { m[i] = i; }\nOutput.printLine(\"{Map.size(m)}\");",
        "",
    ),
    (
        "Core.Map",
        "Output.printLine(\"{grow(N)}\");",
        "function grow(int n): int {\nmutable Map<string, int> m = new Map<string, int>();\nfor (int i in 0..n) { m[\"key {i}\"] = i; }\nreturn Map.size(m);\n}",
    ),
    (
        "Core.Set",
        "mutable Set<int> s = Set.of([0]);\nfor (int i in 0..N) { s = Set.add(s, i); }\nOutput.printLine(\"{Set.size(s)}\");",
        "",
    ),
    (
        "Core.Set",
        "Output.printLine(\"{grow(N)}\");",
        "function grow(int n): int {\nmutable Set<string> s = Set.of([\"\"]);\nfor (int i in 0..n) { s = Set.add(s, \"key {i}\"); }\nreturn Set.size(s);\n}",
    ),
    (
        "",
        "mutable string s = \"\";\nfor (int i in 0..N) { s = s + \"xy\"; }\nOutput.printLine(s);",
        "",
    ),
    (
        "",
        "Output.printLine(grow(N));",
        "function grow(int n): string {\nmutable string s = \"\";\nfor (int i in 0..n) { s = s + \"xy\"; }\nreturn s;\n}",
    ),
    (
        "",
        "Channel<int> ch = Channel.create();\nfor (int i in 0..N) { ch.send(i); }\nOutput.printLine(\"{ch.receive()}\");",
        "",
    ),
    (
        "",
        "for (int i in 0..N) { Output.printLine(\"line {i}\"); }",
        "",
    ),
    (
        "Core.List,Core.DebugModule,Core.DebugModule.Debug",
        "discard Debug.dump(List.fill(7, N));",
        "",
    ),
    (
        "Core.List,Core.DebugModule,Core.DebugModule.Debug,Core.Set",
        "discard Debug.dump(Set.of(count(N)));",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }",
    ),
    (
        "Core.List,Core.Deque",
        "var d = new Deque([0]);\nfor (int i in 0..N) { d.pushBack(i); }\nOutput.printLine(\"{d.size()}\");",
        "",
    ),
    (
        "Core.List,Core.PriorityQueue",
        "var d = new PriorityQueue([1]);\nfor (int i in 0..N) { d.insert(i, i); }\nOutput.printLine(\"{d.size()}\");",
        "",
    ),
    (
        "Core.List",
        "List<int> xs = List.map(count(N), function(int x) => x + 1);\nOutput.printLine(\"{List.length(List.filter(xs, function(int x) => x > 5))}\");\nOutput.printLine(\"{List.length(List.sort(xs))}\");\nOutput.printLine(\"{List.length(List.flatMap(xs, function(int x) => [x, x]))}\");",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }",
    ),
    (
        "Core.List,Core.Map",
        "Map<int, List<int>> m = List.groupBy(count(N), function(int x) => x);\nOutput.printLine(\"{Map.size(m)} {Map.size(Map.map(m, function(List<int> v) => 1))}\");",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }",
    ),
    (
        "Core.List",
        "List<int> xs = count(N);\nOutput.printLine(\"{List.concat(xs, xs)[5]}\");\nmutable int n = 0;\nfor (int x in xs) { n = n + x; }\nOutput.printLine(\"{n}\");",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }",
    ),
    (
        "Core.List",
        "mutable List<Point> xs = [new Point(0)];\nfor (int i in 0..N) { xs = List.append(xs, new Point(i)); }\nOutput.printLine(\"{List.length(xs)} {xs == xs}\");",
        "class Point { constructor(public int x) {} }",
    ),
    (
        "Core.List",
        "mutable List<Task<int>> xs = [spawn one(1)];\nfor (int i in 0..2000) { xs = List.append(xs, spawn one(i)); }\nmutable int n = 0;\nfor (Task<int> t in xs) { n = n + t.join(); }\nOutput.printLine(\"{n}\");",
        "function one(int i): int {\nOutput.printLine(\"task {i} with a longer line of text to print\");\nreturn i;\n}",
    ),
    (
        "",
        "Output.printLine(\"{deep(3000)}\");",
        "function deep(int n): int {\nif (n == 0) { return 0; }\nreturn 1 + deep(n - 1);\n}",
    ),
    (
        "Core.Regex,Core.String,Core.List",
        "string s = String.repeat(\"ab \", N);\nfor (string p in [\"(a)(b)\", \"(\\\\w+) \", \"(a|b)+\"]) {\nfor (Regex r in [Regex.compile(p), Regex.compileBacktracking(p), Regex.compileBacktracking(\"(?:(?=[ab ])\" + p + \" ?)+\")]) {\nOutput.printLine(\"{List.length(Regex.findAll(r, s))} {String.length(Regex.replace(r, s, \"x\"))} {List.length(Regex.split(r, s))}\");\n}\n}",
        "",
    ),
    (
        "Core.List,Core.Json,Core.String",
        "string text = \"[\" + String.repeat(\"1, \\\"ab\\\", null, \", N) + \"2]\";\nmatch (Json.parse(text)) { Result.Success(j) => Output.printLine(\"{String.length(Json.stringify(j))}\"), Result.Failure(e) => Output.printLine(\"bad\") };",
        "",
    ),
    (
        "Core.List,Core.String",
        "List<string> words = String.split(String.repeat(\"some words, \", N), \" \");\nOutput.printLine(\"{List.length(words)} {String.length(String.join(words, \"-\"))} {List.length(List.unique(words))} {List.length(List.reverse(words))}\");\nstring s = String.replace(String.repeat(\"ab\", N), \"a\", \"xyz\");\nOutput.printLine(\"{String.length(String.upperCase(s))} {String.length(String.trim(s))} {List.length(String.characters(s))}\");",
        "",
    ),
    (
        "Core.List",
        "mutable List<List<int>> xs = [[0]];\nfor (int i in 0..N) { xs = List.append(xs, [i, i]); }\nmutable int n = 0;\nfor (List<int> x in xs) { n = n + x[0]; }\nOutput.printLine(\"{n}\");",
        "",
    ),
    (
        "Core.List,Core.Map",
        "Map<int, int> m = Map.map(List.groupBy(count(N), function(int x) => x), function(List<int> v) => v[0]);\nOutput.printLine(\"{List.length(Map.keys(m))} {List.length(Map.values(m))} {Map.size(Map.merge(m, m))} {List.length(Map.entries(m))}\");\nmutable int n = 0;\nfor (int k, int v in m) { n = n + k + v; }\nOutput.printLine(\"{n}\");",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }",
    ),
    (
        "Core.List,Core.Set",
        "Set<int> s = Set.of(count(N));\nOutput.printLine(\"{Set.size(Set.union(s, s))} {Set.size(Set.intersection(s, s))} {Set.size(Set.difference(s, s))}\");\nOutput.printLine(\"{List.length(List.sortWith(count(N), function(int a, int b) => b - a))} {List.length(List.chunk(count(N), 2))} {List.length(List.zip(count(N), count(N)))}\");",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }",
    ),
    (
        "Core.List",
        "mutable List<(int) => int> xs = [function(int x) => x];\nfor (int i in 0..N) { xs = List.append(xs, function(int x) => x + i); }\nOutput.printLine(\"{List.length(xs)} {xs[7](1)}\");",
        "",
    ),
    (
        "Core.List",
        "Output.printLine(\"{ints(count(N))} {texts(List.fill(\"a longer text than fits inline\", N))} {both(count(N))}\");",
        "function count(int n): List<int> { mutable List<int> xs = [0]; for (int i in 1..n) { xs = List.append(xs, i); } return xs; }\n\
         function ints(List<int> xs): int {\nmutable int n = 0;\nfor (int i in 0..5) { List<int> more = List.append(xs, i); n = n + List.length(more) + List.length(xs); }\nreturn n;\n}\n\
         function texts(List<string> xs): int {\nmutable int n = 0;\nfor (int i in 0..5) { List<string> more = List.append(xs, \"{i}\"); n = n + List.length(more) + List.length(xs); }\nreturn n;\n}\n\
         function both(List<int> given): int {\nmutable List<int|string> xs = [1, \"two\"];\nfor (int i in given) { xs = List.append(xs, i); }\nmutable int n = 0;\nfor (int i in 0..5) { List<int|string> more = List.append(xs, i); n = n + List.length(more) + List.length(xs); }\nreturn n;\n}",
    ),
];

#[test]
fn every_table_of_a_running_program_asks_before_it_grows() {
    let mut failed = Vec::new();
    let mut check = |name: &str, src: &str| {
        for (engine, run) in [
            ("vm", cmd_run_exit as fn(&str) -> _),
            ("tree-walker", cmd_treewalk_exit),
        ] {
            if name.starts_with("bench/") && engine == "tree-walker" {
                continue; // minutes, and the same functions as on the VM
            }
            let started = std::time::Instant::now();
            UNASKED.lock().unwrap().clear();
            ON.store(true, Relaxed);
            let out = run(src);
            ON.store(false, Relaxed);
            if let Err(e) = out {
                failed.push(format!("{name} on {engine} does not run: {e}"));
            }
            for place in UNASKED.lock().unwrap().iter() {
                failed.push(format!("{name} on {engine}: {place}"));
            }
            eprintln!("{name} {engine} {:?}", started.elapsed());
        }
    };
    for (i, (imports, main, beside)) in PROGRAMS.iter().enumerate() {
        let imports = imports.split(',').filter(|m| !m.is_empty());
        let imports: String = imports.map(|m| format!("import {m};\n")).collect();
        let main = main.replace("N", "200000");
        check(
            &format!("program {i}"),
            &format!(
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                 {imports}#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{main}\n}}\n{beside}\n"
            ),
        );
    }
    if let Ok(more) = std::env::var("ASKED_FIRST_ALSO") {
        for path in more.split(',').filter(|p| !p.is_empty()) {
            check(path, &std::fs::read_to_string(path).unwrap());
        }
    }
    assert!(failed.is_empty(), "{}\n{}", failed.len(), failed.join("\n"));
}
