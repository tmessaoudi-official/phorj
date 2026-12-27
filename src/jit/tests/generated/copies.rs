//! `T b = a;` keeps the value it was given whatever happens to `a` after it: fixed programs, and seeded
//! ones that copy, grow, replace and write strings, lists, maps and fields in every order. Each runs on
//! the tree-walker, the VM and the VM with the JIT, as a function called again and as a loop in `main`.
//! `PHORJ_JIT_GEN_N` and `PHORJ_JIT_GEN_SEED` apply as in the parent module.

use super::program::Rng;

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
    import Core.List;\nimport Core.Map;\nimport Core.String;\n\
    class P { constructor(public mutable string s) {} \
    function put(int i): int { this.s = \"put {i} into the field of the object\"; return i; } \
    function far(int i): int { return this.near(i) + 0; } function near(int i): int { return this.put(i); } }\n\
    class Q { constructor(public string s) {} \
    function held(): string { string t = this.s; int k = String.length(this.s) + size(this.s); string o = \"o{k}\"; return t + o; } }\n\
    function size(string s): int { return String.length(s); }\n\
    #[Entry(kind: EntryKind.Cli)]\n";

/// The output every engine agrees on, and whether native code ran.
pub(super) fn agreed(src: &str) -> (String, bool) {
    let walker =
        crate::cli::cmd_treewalk(src).unwrap_or_else(|e| panic!("tree-walker: {e}\n{src}"));
    let program = super::super::compile_source(src);
    let vm = crate::vm::Vm::new(&program).run().expect("no fault");
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let jit = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("no fault");
    assert_eq!(vm, walker, "VM and tree-walker\n{src}");
    assert_eq!(jit, vm, "with the JIT and without it\n{src}");
    let cache = cache.borrow();
    (vm, cache.hits + cache.loop_runs > 0)
}

/// The imports are used once each, so a body may leave any of them out.
const USES: &str =
    "discard List.length([1]); discard Map.size([1 => 1]); discard String.length(\"\"); discard new Q(\"q\").held();";

#[test]
fn a_copy_keeps_its_value() {
    for (what, body, want) in [
        (
            "a string that grows",
            "mutable string a = \"a\" + \"b\"; string t = a; for (int i in 0..n) { a = a + \"x\"; } return t + \"|\" + a;",
            "ab|abxxx",
        ),
        (
            "the copy grows",
            "mutable string a = \"a\" + \"b\"; mutable string t = a; for (int i in 0..n) { t = t + \"x\"; } return t + \"|\" + a;",
            "abxxx|ab",
        ),
        (
            "a string that is replaced",
            "mutable string a = \"a\" + \"b\"; mutable string out = \"\"; \
             for (int i in 0..n) { string t = a; a = \"n{i}\"; string o = \"o{i}\"; out = out + t + o; } return out;",
            "abo0n0o1n1o2",
        ),
        (
            "a copy of the copy",
            "mutable string a = \"a\" + \"b\"; mutable string out = \"\"; \
             for (int i in 0..n) { string t = a; string u = t; a = \"n{i}\"; string o = \"o{i}\"; out = out + u + o; } return out;",
            "abo0n0o1n1o2",
        ),
        (
            "a copy in one arm",
            "mutable string a = \"a\" + \"b\"; mutable string out = \"\"; \
             for (int i in 0..n) { string t = if (i % 2 == 0) { a } else { \"lit\" }; a = \"n{i}\"; string o = \"o{i}\"; \
             out = out + t + o; } return out;",
            "abo0lito1n1o2",
        ),
        (
            "a list that grows",
            "mutable List<int> xs = List.append(new List<int>(), 7); mutable int seen = 0; \
             for (int i in 0..n) { List<int> ys = xs; xs = List.append(xs, i); seen = seen * 10 + List.length(ys); } \
             return \"{seen} {List.length(xs)}\";",
            "123 4",
        ),
        (
            "a map that is written",
            "mutable Map<string, int> m = [\"a\" => 1]; mutable int seen = 0; \
             for (int i in 0..n) { Map<string, int> k = m; m[\"n{i}\"] = i; m[\"a\"] = i + 5; seen = seen * 100 + Map.size(k) * 10 + k[\"a\"]; } \
             return \"{seen} {Map.size(m)}\";",
            "112536 4",
        ),
        (
            "a field that is set",
            "P p = new P(\"a\" + \"b\"); mutable string out = \"\"; \
             for (int i in 0..n) { string t = p.s; p.s = \"n{i}\"; string o = \"o{i}\"; out = out + t + o; } return out;",
            "abo0n0o1n1o2",
        ),
        (
            "a field that a method sets",
            "P p = new P(\"a\" + \"b\"); mutable string out = \"\"; \
             for (int i in 0..n) { string t = p.s; int k = p.put(i); string o = \"other {k} text that is as long as it\"; \
             out = out + String.length(t) + \" \" + String.length(o) + \" \"; } return out;",
            "2 34 34 34 34 34 ",
        ),
        (
            "a field that a method's callee sets",
            "P p = new P(\"a\" + \"b\"); mutable string out = \"\"; \
             for (int i in 0..n) { string t = p.s; int k = p.far(i); string o = \"other {k} text that is as long as it\"; \
             out = out + t + o; } return out;",
            "abother 0 text that is as long as itput 0 into the field of the objectother 1 text that is as long as it\
             put 1 into the field of the objectother 2 text that is as long as it",
        ),
        (
            "a field of an object that is replaced",
            "mutable P p = new P(\"a\" + \"b\"); mutable string out = \"\"; \
             for (int i in 0..n) { string t = p.s; p = new P(\"n{i}\"); string o = \"o{i}\"; out = out + t + o; } return out;",
            "abo0n0o1n1o2",
        ),
        (
            "a field of a choice whose first object is replaced",
            "mutable P p = new P(\"p\" + \"0\"); mutable P q = new P(\"q\" + \"0\"); mutable string out = \"\"; \
             for (int i in 0..n) { string t = (if (i >= 0) { p } else { q }).s; p = new P(\"new value {i} of the field, a long one\"); \
             string o = \"other text {i} that is as long as it\"; out = out + t + o; } return out;",
            "p0other text 0 that is as long as itnew value 0 of the field, a long oneother text 1 that is as long as it\
             new value 1 of the field, a long oneother text 2 that is as long as it",
        ),
        (
            "a field of a choice whose second object is replaced",
            "mutable P p = new P(\"p\" + \"0\"); mutable P q = new P(\"q\" + \"0\"); mutable string out = \"\"; \
             for (int i in 0..n) { string t = (if (i < 0) { p } else { q }).s; q = new P(\"new value {i} of the field, a long one\"); \
             string o = \"other text {i} that is as long as it\"; out = out + t + o; } return out;",
            "q0other text 0 that is as long as itnew value 0 of the field, a long oneother text 1 that is as long as it\
             new value 1 of the field, a long oneother text 2 that is as long as it",
        ),
        (
            "a choice stored over a copy",
            "mutable string a = \"a{n}\"; mutable string b = \"b{n} is a string of more than 22 bytes\"; mutable string out = \"\"; \
             for (int i in 0..n) { mutable string t = a; t = if (i < 0) { a } else { b }; b = \"new value {i} of b, a long one\"; \
             string o = \"other text {i} as long as it\"; out = out + t + o; } return out;",
            "b3 is a string of more than 22 bytesother text 0 as long as itnew value 0 of b, a long oneother text 1 as long as it\
             new value 1 of b, a long oneother text 2 as long as it",
        ),
        (
            "a copy that is appended to a list",
            "mutable List<string> out = new List<string>(); mutable string a = \"a\" + \"b\"; \
             for (int i in 0..n) { string t = a; out = List.append(out, t); a = \"n{i}\"; } \
             return out[0] + out[1] + out[2];",
            "abn0n1",
        ),
        (
            "a copy of a string that stays, appended to a list that goes",
            "string a = \"a{n}\"; mutable List<string> out = new List<string>(); \
             for (int i in 0..n) { string t = a; out = List.append(out, t); } out = new List<string>(); \
             string o = \"o{n}\"; string p = \"p{n}\"; return a + o + p;",
            "a3o3p3",
        ),
        (
            "a copy of a field, appended to a list",
            "P p = new P(\"a{n}\"); mutable List<string> out = new List<string>(); \
             for (int i in 0..n) { string t = p.s; out = List.append(out, t); p.s = \"n{i}\"; } \
             return out[0] + out[1] + out[2];",
            "a3n0n1",
        ),
        (
            "a copy of a field whose value a call takes",
            "return new Q(\"a{n}\").held() + new Q(\"b{n}\").held();",
            "a3o4b3o4",
        ),
    ] {
        let body = body.replace(
            "String.length(t) + \" \" + String.length(o) + \" \"",
            "\"{String.length(t)} {String.length(o)} \"",
        );
        let src = format!(
            "{HEAD}function main(): void {{ {USES} for (int r in 0..3) {{ Output.printLine(f(3)); }} }}\n\
             function f(int n): string {{ {body} }}\n"
        );
        let (out, _) = agreed(&src);
        assert_eq!(out, format!("{want}\n").repeat(3), "{what}");
    }
}

/// A copy of `a` in one block and a read of `out` in the next stand at the same place of the stack: what
/// one borrows says nothing of the other.
#[test]
fn a_copy_in_one_block_does_not_keep_the_next_off_native_code() {
    let src = format!(
        "{HEAD}function main(): void {{ {USES} for (int r in 0..3) {{ Output.printLine(\"{{f(3)}}\"); }} }}\n\
         function f(int n): int {{ mutable string a = \"a\" + \"1\"; mutable string out = \"o\"; \
         for (int i in 0..n) {{ string t = a; out = out + t; }} for (int i in 0..n) {{ out = out + a; }} \
         return String.length(out); }}\n"
    );
    assert_eq!(agreed(&src).0, "13\n13\n13\n");
    let program = super::super::compile_source(&src);
    let f = super::super::func_index(&program, "f");
    assert!(crate::jit::Compiled::compile_unboxed(&program, f).is_ok());
}

/// One statement of a generated loop body; `n` numbers what it declares. The loop of `main` has strings
/// and numbers only: native code is not entered there with an object, a map or a list that is written.
fn statement(
    rng: &mut Rng,
    n: usize,
    in_main: bool,
    texts: &mut Vec<String>,
    lists: &mut Vec<String>,
) -> String {
    let text = texts[rng.below(texts.len() as u64) as usize].clone();
    let own = rng.pick(&["a", "b"]);
    match rng.below(if in_main { 9 } else { 18 }) {
        0 | 1 => {
            texts.push(format!("t{n}"));
            format!("string t{n} = {text};")
        }
        2 => {
            texts.push(format!("o{n}"));
            format!("string o{n} = \"o{n} {{i}}\";")
        }
        3 | 4 => format!("{own} = {own} + \"{n}\";"),
        5 => format!("{own} = \"new {n} {{i}}\";"),
        6 => format!("{own} = {text} + \".\";"),
        7 => format!("k = k * 7 % 1000003 + String.length({text});"),
        8 => {
            let other = texts[rng.below(texts.len() as u64) as usize].clone();
            texts.push(format!("c{n}"));
            format!("string c{n} = if (k % 2 == 0) {{ {text} }} else {{ {other} }};")
        }
        9 => {
            texts.push(format!("q{n}"));
            format!("string q{n} = p.s;")
        }
        10 => format!("p.s = \"field {n} {{i}}\";"),
        11 => format!("k = k + p.put(i + {n});"),
        12 => {
            let list = lists[rng.below(lists.len() as u64) as usize].clone();
            lists.push(format!("l{n}"));
            format!("List<int> l{n} = {list}; xs = List.append(xs, i + {n}); k = k * 3 % 1000003 + List.length(l{n});")
        }
        13 => format!("xs = List.append(xs, i + {n});"),
        14 | 15 => {
            texts.push(format!("f{n}"));
            let (one, two) = rng.pick(&[("p", "q"), ("q", "p")]);
            format!("string f{n} = (if (k % 2 == 0) {{ {one} }} else {{ {two} }}).s;")
        }
        16 => {
            let own = rng.pick(&["p", "q"]);
            format!("{own} = new P(\"object {n} {{i}}\");")
        }
        _ => format!("Map<string, int> d{n} = m; m[\"a\"] = i + {n}; k = k + d{n}[\"a\"];"),
    }
}

/// The body of a generated function, or of `main`, without its result.
fn body(rng: &mut Rng, in_main: bool) -> String {
    let mut texts = vec!["a".to_string(), "b".to_string()];
    let mut lists = vec!["xs".to_string()];
    let count = 2 + rng.below(6) as usize;
    let lines: Vec<String> = (0..count)
        .map(|n| statement(rng, n, in_main, &mut texts, &mut lists))
        .collect();
    let seen = texts[rng.below(texts.len() as u64) as usize].clone();
    let last = lists[rng.below(lists.len() as u64) as usize].clone();
    let (held, kept, turns) = if in_main {
        ("", String::new(), 5000)
    } else {
        (
            "mutable List<int> xs = [4]; mutable Map<string, int> m = [\"a\" => 1]; \
             mutable P p = new P(\"p\" + \"1\"); mutable P q = new P(\"q\" + \"1\");",
            format!("k = k + List.length({last});"),
            9,
        )
    };
    format!(
        "mutable string a = \"a\" + \"1\"; mutable string b = \"b is a string of more than 22 bytes\"; mutable int k = 0; \
         {held} mutable string out = \"\"; \
         for (int i in 0..{turns}) {{ {} if (i % 7 < 2 && String.length(out) < 4000) {{ out = out + {seen} + \";\"; }} {kept} }}",
        lines.join(" ")
    )
}

#[test]
fn a_copy_keeps_its_value_in_generated_programs() {
    let n = super::env_u64("PHORJ_JIT_GEN_N", super::DEFAULT_N);
    let first = super::env_u64("PHORJ_JIT_GEN_SEED", super::FIRST_SEED);
    let mut native = 0;
    for seed in first..first + n {
        eprintln!("jit-copies seed {seed}"); // names the seed even if the process dies natively
        let rng = &mut Rng::new(seed);
        let end = "out + a + b + \" k {k}\"";
        let (function, main) = (body(rng, false), body(rng, true));
        let src = format!(
            "{HEAD}function main(): void {{ {USES} for (int r in 0..3) {{ Output.printLine(f(r)); }} \
             {main} Output.printLine({end}); }}\nfunction f(int r): string {{ {function} return {end} + p.s; }}\n"
        );
        native += u64::from(agreed(&src).1);
        if let Ok(dir) = std::env::var("COPIES_DUMP") {
            std::fs::write(format!("{dir}/s{seed}.phg"), &src).unwrap();
        }
    }
    eprintln!("jit-copies: {n} programs, {native} ran native code");
    assert!(native * 4 >= n, "native code ran in {native} of {n}");
}
