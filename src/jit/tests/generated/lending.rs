//! Seeded programs that pass lists and maps to functions that read them, keep them, pass them on, call each
//! other or throw, while the caller goes on growing, writing and replacing its own. A word lent is a word
//! two frames hold: one freed too early or written in place shows as another output than the VM's.
//! `PHORJ_JIT_GEN_N` and `PHORJ_JIT_GEN_SEED` apply as in the parent module.

use super::super::hot_loops::engines;
use super::program::Rng;

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
    import Core.List;\nimport Core.Map;\nimport Core.String;\nimport Core.Runtime.Error;\n\
    class BadError implements Error { constructor(public string message) {} }\n\
    class Bag { constructor(public mutable List<int> xs, public mutable List<string> ns, public mutable Map<string, int> m) {} \
    function grow(List<int> ys, int i): int { this.xs = List.append(this.xs, i); return List.length(ys) + List.length(this.xs); } \
    function read(List<int> ys, List<string> ns, Map<string, int> m, int i): int { return f0(ys, this.ns, m, i, 1) + f0(this.xs, ns, this.m, i, 0); } }\n\
    function up(int i): List<int> { mutable List<int> xs = [i]; xs = List.append(xs, i + 1); return xs; }\n\
    function named(int i): List<string> { mutable List<string> ns = [\"a name of more than 22 bytes {i}\"]; ns = List.append(ns, \"n{i}\"); return ns; }\n\
    function risky(List<int> xs, Map<string, int> m, int i): int throws BadError { if (i % 3 == 0) { throw new BadError(\"i\"); } return xs[0] + m[\"a\"]; }\n";

/// The imports are used once each, so a body may leave any of them out.
const USES: &str =
    "discard List.length([1]); discard Map.size([1 => 1]); discard String.length(\"\");";

const KEYS: [&str; 4] = ["a", "b", "n{i % 3}", "a key of more than 22 bytes {i % 2}"];

/// One statement of a function that is given `xs`, `ns`, `m`, `i` and `d`, the calls it may still make.
fn reads(rng: &mut Rng, n: usize, functions: usize) -> String {
    let key = rng.pick(&KEYS);
    let other = rng.below(functions as u64);
    match rng.below(16) {
        0 => "for (int x in xs) { k = k * 3 % 1000003 + x; }".to_string(),
        1 => "for (string s in ns) { k = k + String.length(s); }".to_string(),
        2 => "for (int x in xs) { if (x == i) { break; } for (int y in xs) { k = (k + x * y) % 1000003; } }".to_string(),
        3 => "k = k + xs[i % List.length(xs)];".to_string(),
        4 => "k = k + String.length(ns[i % List.length(ns)]);".to_string(),
        5 => "k = k + m[\"a\"] + Map.size(m);".to_string(),
        6 => format!("if (Map.has(m, \"{key}\")) {{ k = k + m[\"{key}\"]; }}"),
        7 => "if (List.contains(xs, i)) { k = k + 5; }".to_string(),
        8 | 9 => format!("if (d > 0) {{ k = k + f{other}(xs, ns, m, i + {n}, d - 1); }}"),
        10 => format!("if (d > 0) {{ k = k + f{other}(up(i), ns, m, i, d - 1); }}"),
        11 => format!("try {{ k = k + risky(xs, m, i + {n}); }} catch (BadError e) {{ k = k + xs[0]; }}"),
        12 => format!("List<int> l{n} = xs; k = k + List.length(l{n});"),
        13 => format!("List<int> l{n} = List.append(xs, i); k = k + List.length(l{n}) + l{n}[0];"),
        14 => "if (k % 11 == 0) { return k + List.length(xs); }".to_string(),
        _ => format!("k = k + List.length(xs) * {n};"),
    }
}

/// One statement of the caller; `xs`, `ns` and `m` are its own.
fn calls(rng: &mut Rng, n: usize, functions: usize, in_main: bool) -> String {
    let f = rng.below(functions as u64);
    let xs = rng.pick(&["xs", "xs", "ys", "[i, 2]", "up(i)"]);
    let ns = rng.pick(&["ns", "ns", "[\"one\", \"two {i}\"]", "named(i)"]);
    let key = rng.pick(&KEYS);
    match rng.below(if in_main { 4 } else { 14 }) {
        0..=2 => format!("k = (k * 7 + f{f}({xs}, {ns}, m, i + {n}, 2)) % 1000003;"),
        3 if in_main => format!("k = k + sound({xs}, m, i);"),
        3 => format!("try {{ k = k + risky({xs}, m, i); }} catch (BadError e) {{ k = k + 1; }}"),
        4 => format!("xs = List.append(xs, i + {n});"),
        5 => format!("ns = List.append(ns, \"g{n} {{i}}\");"),
        6 => format!("m[\"{key}\"] = i + {n};"),
        7 => format!("xs = [i, {n}];"),
        8 => format!("List<int> c{n} = xs; k = k + f{f}(c{n}, ns, m, i, 1); xs = List.append(xs, i); k = k + f{f}(c{n}, ns, m, i, 1);"),
        9 => format!("k = k + bag.read({xs}, {ns}, m, i);"),
        10 => format!("k = k + bag.grow({xs}, i) + bag.grow(bag.xs, {n});"),
        11 => "bag.xs = [i, i + 1]; bag.m = [\"a\" => i];".to_string(),
        12 => format!("k = k + f{f}(bag.xs, bag.ns, bag.m, i, 1);"),
        _ => format!("bag.ns = List.append(bag.ns, \"h{n}\"); k = k + f{f}({xs}, bag.ns, m, i, 0);"),
    }
}

fn lines(count: u64, mut line: impl FnMut(usize) -> String) -> String {
    let all: Vec<String> = (0..count as usize).map(&mut line).collect();
    all.join(" ")
}

#[test]
fn a_lent_word_is_whole_in_generated_programs() {
    // A program costs three engines thousands of calls each, so a fifth of the count.
    let n = super::env_u64("PHORJ_JIT_GEN_N", super::DEFAULT_N) / 5;
    let first = super::env_u64("PHORJ_JIT_GEN_SEED", super::FIRST_SEED);
    // Programs whose own loop ran natively, and those that called a function natively.
    let (mut loops, mut calls_native) = (0, 0);
    for seed in first..first + n {
        eprintln!("jit-lending seed {seed}"); // names the seed even if the process dies natively
        let rng = &mut Rng::new(seed);
        let functions = 1 + rng.below(3) as usize;
        let mut src = format!(
            "{HEAD}function sound(List<int> xs, Map<string, int> m, int i): int {{ try {{ return risky(xs, m, i); }} catch (BadError e) {{ return xs[0]; }} }}\n"
        );
        for f in 0..functions {
            let count = 1 + rng.below(4);
            let body = lines(count, |n| reads(rng, n, functions));
            src += &format!(
                "function f{f}(List<int> xs, List<string> ns, Map<string, int> m, int i, int d): int {{ mutable int k = 1; {body} return k; }}\n"
            );
        }
        let (count, more) = (1 + rng.below(6), 1 + rng.below(3));
        let body = lines(count, |n| calls(rng, n, functions, false));
        let main = lines(more, |n| calls(rng, n, functions, true));
        let own = "List<int> ys = [3, 1, 2]; mutable int k = 0;";
        let long = "\"a name of more than 22 bytes\"";
        src += &format!(
            "function g(int r): int {{ {own} mutable List<int> xs = [4, r]; mutable List<string> ns = [\"n\", {long}]; \
             mutable Map<string, int> m = [\"a\" => r]; mutable Bag bag = new Bag([r], [\"q{{r}}\"], [\"a\" => 8]); \
             for (int i in 0..12) {{ {body} }} return k + List.length(xs) + Map.size(m) + List.length(bag.xs); }}\n\
             #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{ {USES} for (int r in 0..4) {{ Output.printLine(\"{{g(r)}}\"); }} \
             {own} List<int> xs = [4, 5]; List<string> ns = [\"n\", {long}]; Map<string, int> m = [\"a\" => 6, \"b\" => 7]; \
             for (int i in 0..4600) {{ {main} }} Output.printLine(\"{{k}} {{List.length(xs)}} {{Map.size(m)}} {{ns[1]}} {{ys[0]}}\"); }}\n"
        );
        let (out, cache, main) = engines(&src);
        assert!(out.is_ok(), "{out:?}\n{src}");
        loops += u64::from(cache.runs_loop(main));
        calls_native += u64::from(cache.hits > 0);
    }
    eprintln!("jit-lending: {n} programs, {loops} native loops, {calls_native} with native calls");
    assert!(
        loops * 4 >= n * 3,
        "main's loop was native in {loops} of {n}"
    );
    assert!(
        calls_native * 4 >= n,
        "a call was native in {calls_native} of {n}"
    );
}
