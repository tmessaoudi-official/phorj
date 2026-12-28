//! `s = s + a + b` appends to `s` in place. A later part may call code that throws, and then a `catch` finds
//! `s` as it was: the output is the oracle's. Refusing such a shape is right too, only slow (each round copies
//! the whole string), which no output shows: so the analysis itself is asked as well.

use super::catch_pads::throws_like_the_oracle;
use super::*;
use crate::chunk::Op;

/// How many of the appends in `bench`, whose loop runs `stmt`, are done in place, and how many there are.
/// `plain` never throws, `bad` does, `far` throws through `bad`; the function has a `catch` in any case.
fn in_place(stmt: &str) -> (usize, usize) {
    let src = format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         import Core.Output;\nimport Core.String;\nimport Core.Error;\n\
         class BadError implements Error {{ constructor(public string message) {{}} }}\n\
         function plain(int n): string {{ if (n % 3 == 0) {{ return \"ab\"; }} return \"c\"; }}\n\
         function bad(int n): string throws BadError {{ if (n == 5) {{ throw new BadError(\"x\"); }} return \"d\"; }}\n\
         function far(int n): string throws BadError {{ return bad(n)?; }}\n\
         function bench(int n): int {{ mutable string s = \"\"; mutable int i = 0; mutable int a = 0;\n\
         while (i < n) {{ try {{ {stmt} a = a + String.length(bad(i)); }} catch (BadError e) {{ a = a + 7; }} i = i + 1; }}\n\
         return String.length(s) + a; }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{bench(9)}}\"); }}"
    );
    let program = compile_source(&src);
    let named = |f: &crate::chunk::Function| f.name == "bench" || f.name.ends_with(".bench");
    let bench = program.functions.iter().position(named).expect("bench");
    let func = &program.functions[bench];
    let code = &func.chunk.code;
    let (_, _, info) = resolve_unboxed_graph(&program, bench, None).expect("bench compiles");
    assert!(info.thrown_class.is_some(), "the graph throws");
    let params = vec![Kind::Int; func.arity];
    let mut found = UbDiscovery::default();
    let seen = unboxed_analyze(&program, bench, &params, &info, &mut found).expect("analyzed");
    let is_leader = leaders(code, &reachable(code), &func.chunk.consts);
    let links: Vec<usize> = (0..code.len())
        .filter(|ip| matches!(code[*ip], Op::Concat(2)))
        .collect();
    let done = links
        .iter()
        .filter(|ip| accumulator_chain(code, &seen.depth_at, &is_leader, **ip).is_some());
    (done.count(), links.len())
}

#[test]
fn every_append_is_done_in_place_whatever_is_called() {
    for (stmt, links) in [
        ("s = s + plain(i);", 1),
        ("s = s + bad(i);", 1),
        ("s = s + bad(i) + \"k\";", 2),
        ("s = s + \"abc\" + plain(i);", 2),
        ("s = s + \"abc\" + bad(i);", 2),
        ("s = s + plain(i) + far(i) + \"k\";", 3),
    ] {
        assert_eq!(in_place(stmt), (links, links), "{stmt}");
    }
}

/// `nam(n)` throws for every third n; `chk` comes with the harness.
const NAM: &str = "function nam(int n): string throws BadError { if (n % 3 == 0) { throw new BadError(\"bad\"); } return \"x{n}\"; }\n";

/// Runs `body` once a round, with `s` (declared by `decl`) read after it whether it threw or not, and other
/// strings built before `s` is read: a buffer freed twice is then somebody else's.
fn keeps_s(decl: &str, body: &str) {
    throws_like_the_oracle(
        &format!(
            "{NAM}function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
             while (i < iters) {{ {decl}\n\
             try {{ {body} }} catch (BadError e) {{ acc = acc + 1000; }}\n\
             mutable string x = \"x{{i}}\"; mutable string y = \"yy{{i}}\"; x = x + \"12\" + \"3\"; y = y + \"4\" + \"{{i}}.\";\n\
             s = s + \"e\" + \"f\"; if (s == \"q{{i}}ef\") {{ acc = acc + 7; }} if (x == y) {{ acc = acc + 100000; }}\n\
             acc = acc + String.length(s) * 5 + String.length(x) * 3 + String.length(y); i = i + 1; }} return acc; }}"
        ),
        &[1, 4, 300],
        true,
    );
}

#[test]
fn a_throw_leaves_a_string_of_any_origin_as_it_was() {
    for decl in [
        "mutable string s = \"\";",
        "mutable string s = \"a constant\";",
        "mutable string s = \"q{i}\";",
        "mutable string s = \"a text that is longer than a slot {i}\";",
        "mutable string s = \"q\"; s = s + \"{i}.\";",
    ] {
        keeps_s(decl, "s = s + \"abc\" + nam(i);");
    }
}

#[test]
fn a_throw_from_any_part_of_a_chain_undoes_all_of_it() {
    for body in [
        "s = s + nam(i) + \"abc\";",
        "s = s + \"abc\" + nam(i + 1) + nam(i) + \"z\";",
        "s = s + \"p{i}-{acc}\" + \"{i}{i}\" + nam(i);",
        "s = s + \"abc\" + \"[{nam(i)}]\";",
        "s = s + \"a part that does not fit into one slot\" + nam(i);",
        "s = s + \"abc\" + nam(i); s = s + \"def\" + nam(i + 1);",
        "s = s + \"abc\" + \"{chk(i)}.\"; s = s + \"d\" + \"{chk(i + 2)}.\" + \"e\";",
    ] {
        keeps_s("mutable string s = \"q{i}\";", body);
    }
}

#[test]
fn a_throw_that_leaves_the_function_frees_its_string_once() {
    throws_like_the_oracle(
        &format!(
            "{NAM}function build(int m): string throws BadError {{ mutable string s = \"start of the text {{m}} \"; s = s + \"abcdefghij\" + nam(m)? + \"z\"; return s; }}\n\
             function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
             while (i < iters) {{ try {{ acc = acc + String.length(build(i)); }} catch (BadError e) {{ acc = acc + 1; }}\n\
             mutable string x = \"x{{i}}\"; mutable string y = \"yy{{i}}\"; x = x + \"1\" + \"2\"; y = y + \"3\" + \"4{{i}}\";\n\
             if (x == y) {{ acc = acc + 1000; }} acc = acc + String.length(x) * 3 + String.length(y); i = i + 1; }} return acc; }}"
        ),
        &[1, 4, 600],
        true,
    );
}

/// `s` is a second name of `t`, which stays what it was, thrown or not (left to the VM today).
#[test]
fn an_append_to_a_second_name_leaves_the_first_alone() {
    throws_like_the_oracle(
        &format!(
            "{NAM}function two(int n): int throws BadError {{ string t = \"the first name {{n}}\"; mutable string s = t;\n\
             s = s + \"abc\" + nam(n)? + \"z\"; mutable string x = \"other {{n}}\"; x = x + \"1\" + \"2\"; return String.length(s) * 100 + String.length(t) + String.length(x); }}\n\
             function from(string p, int n): int throws BadError {{ mutable string s = p; s = s + \"abc\" + nam(n)?; return String.length(s) * 100 + String.length(p); }}\n\
             function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
             while (i < iters) {{ try {{ acc = acc + two(i); }} catch (BadError e) {{ acc = acc + 1; }}\n\
             string q = \"q{{i}} of the caller\"; try {{ acc = acc + from(q, i + 1); }} catch (BadError e) {{ acc = acc + 1; }}\n\
             mutable string y = \"y{{i}}\"; y = y + \"3\" + \"4\"; if (y == q) {{ acc = acc + 100000; }}\n\
             acc = acc + String.length(q) * 3 + String.length(y); i = i + 1; }} return acc; }}"
        ),
        &[1, 4, 300],
        false,
    );
}

/// 40 calls are each in the middle of a chain, more than there are records.
#[test]
fn more_open_chains_than_records_still_undo_each_its_own() {
    throws_like_the_oracle(
        &format!(
            "{NAM}function deep(int d, int n): string throws BadError {{ mutable string s = \"<{{d}}\";\n\
             if (d == 0) {{ return nam(n)?; }}\n\
             if (d % 7 == 0) {{ try {{ s = s + \"try\" + deep(d - 1, n) + \">\"; }} catch (BadError e) {{ s = s + \"caught\" + \"{{d}}.\"; }} return s; }}\n\
             s = s + \"in\" + deep(d - 1, n)? + \">\"; return s; }}\n\
             function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
             while (i < iters) {{ string r = \"{{i}}.\"; try {{ string got = deep(40 + i % 3, i); acc = acc + String.length(got);\n\
             if (got == r) {{ acc = acc + 100000; }} }} catch (BadError e) {{ acc = acc + 1; }}\n\
             mutable string x = \"x{{i}}\"; x = x + \"1\" + \"2\"; acc = acc + String.length(x); i = i + 1; }} return acc; }}"
        ),
        &[1, 4, 60],
        true,
    );
}

/// With no record free a chain appends to a heap string, which is given back as it is when the next round
/// opens it: a copy a round would make the loop quadratic, and no output shows that.
#[test]
fn the_helpers_open_and_undo_with_and_without_a_record() {
    let text = |ctx: &UbCtx, w: i64| String::from_utf8(ctx.str_bytes(w).unwrap().to_vec()).unwrap();
    let mut ctx = UbCtx::new(&[]);
    let new = |ctx: &mut UbCtx, s: &str| ctx.alloc(Value::Str(crate::phstr::PhStr::new(s)));
    let (more, short) = (new(&mut ctx, "+ more ☃"), new(&mut ctx, "é"));
    let check = |ctx: &mut UbCtx, tag: i64| {
        let word = new(ctx, "some text of 26 letters...");
        let kept = rt_u_acc_open(ctx, word, 1);
        assert_eq!((kept.word & UB_TAG_ACC, kept.len), (tag, 26));
        assert_ne!(kept.word, word, "the caller keeps its string");
        let opened = rt_u_acc_open(ctx, word, 0);
        for _ in 0..3 {
            let longer = rt_u_acc_append(ctx, opened.word, more, 1);
            assert_eq!(longer, opened.word, "in place");
            assert_eq!(text(ctx, longer), "some text of 26 letters...+ more ☃");
            assert_eq!(rt_u_str_len(ctx, longer, 0), 34, "characters");
            rt_u_acc_undo(ctx, longer, opened.len);
            assert_eq!(text(ctx, longer), "some text of 26 letters...");
            assert_eq!(rt_u_str_len(ctx, longer, 0), 26, "characters");
        }
        let small = rt_u_acc_open(ctx, short, 1);
        let longer = rt_u_acc_append(ctx, small.word, more, 1);
        assert_eq!((longer, small.len), (small.word, 2), "a short one too");
        rt_u_acc_undo(ctx, longer, small.len);
        assert_eq!(text(ctx, longer), "é");
        opened
    };
    let record = check(&mut ctx, UB_TAG_ACC);
    assert_ne!(record.word & UB_TAG_ACC, 0);
    while rt_u_acc_open(&mut ctx, more, 1).word & UB_TAG_ACC != 0 {}
    let heap = check(&mut ctx, 0);
    let again = rt_u_acc_open(&mut ctx, heap.word, 0);
    assert_eq!((again.word, again.len), (heap.word, 26), "no second copy");
}
