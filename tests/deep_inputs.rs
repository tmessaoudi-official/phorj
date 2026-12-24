//! No input ends a `phg` process by a signal (EV-7): deep sources through every verb that reads one, and
//! message lengths no program can hold through the language server and the debug adapter. The limits
//! themselves are pinned beside the parser; here the real process, on its real stacks, is what is asked.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n";

fn program(before: &str, body: &str) -> String {
    format!("{HEAD}{before}\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{body}\n}}\n")
}

/// A file of this test's own, removed when it goes out of scope.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, text: &str) -> TempFile {
        let path = std::env::temp_dir().join(format!("phg_deep_{}_{name}", std::process::id()));
        std::fs::write(&path, text).unwrap();
        TempFile(path)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0); // left over at worst
    }
}

fn phg(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    let text = stdin.to_string();
    let feed = std::thread::spawn(move || {
        let _ = to.write_all(text.as_bytes()); // the process may stop reading: its exit code is the test
    });
    let out = child.wait_with_output().unwrap();
    feed.join().unwrap();
    out
}

/// The verb ended by itself, with `code`.
#[track_caller]
fn ends(out: &Output, code: i32, what: &str) -> String {
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let tail: String = err.chars().take(400).collect();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{what}: {}\n{tail}",
        out.status
    );
    assert!(!err.contains("panicked at"), "{what}: {tail}");
    err + &String::from_utf8_lossy(&out.stdout)
}

fn n_of(n: usize, open: &str, mid: &str, close: &str) -> String {
    format!("{}{mid}{}", open.repeat(n), close.repeat(n))
}

/// What the parser reads in a loop, with `n` links.
fn chains(n: usize) -> Vec<(&'static str, String)> {
    // Every import is used, so the checker goes on to the deep part.
    let line = |s: String| {
        program(
            "function f(int a): int { return a; }",
            &format!("{s}\nOutput.printLine(\"end\");"),
        )
    };
    vec![
        ("add", line(format!("int x = 1{};", " + 1".repeat(n)))),
        ("pow", line(format!("int x = 1{};", " ** 1".repeat(n)))),
        ("member", line(format!("discard a{};", ".a".repeat(n)))),
        ("index", line(format!("discard a{};", "[0]".repeat(n)))),
        ("call", line(format!("discard a{};", "()".repeat(n)))),
        ("unwrap", line(format!("discard a{};", "!".repeat(n)))),
        ("coalesce", line(format!("int x = 1{};", " ?? 1".repeat(n)))),
        ("pipe", line(format!("int x = 1{};", " |> f".repeat(n)))),
        (
            "else-if",
            line(format!(
                "if (true) {{ }}{}",
                " else if (true) { }".repeat(n)
            )),
        ),
        (
            "attribute",
            format!(
                "{HEAD}#[Entry(kind: a{})] function main(): void {{}}\n",
                ".a".repeat(n)
            ),
        ),
        ("optional", line(format!("int{} x = null;", "? ".repeat(n)))),
        ("block", line(n_of(n, "{", "", "}"))),
        ("if", line(n_of(n, "if (true) {", "", "}"))),
        (
            "type",
            line(format!("{} x = [];", n_of(n, "List<", "int", "> "))),
        ),
        (
            "function type",
            line(format!(
                "var y = function({}int f) => 1;",
                "() => ".repeat(n)
            )),
        ),
        (
            "lambda",
            line(format!("var y = {}1;", "function() => ".repeat(n))),
        ),
        (
            "block lambda",
            line(format!(
                "var y = {};",
                n_of(n, "function(): void { var z = ", "1", "; }")
            )),
        ),
        (
            "pattern",
            line(format!(
                "var q = match (1) {{ {} => 1, default => 2 }};",
                n_of(n, "Some(", "_", ")")
            )),
        ),
        (
            "or-pattern",
            line(format!(
                "var q = {};",
                n_of(n, "match (1) { 1 | 2 => ", "1", ", default => 0 }")
            )),
        ),
    ]
}

#[test]
fn a_source_far_past_the_limits_is_refused_by_every_verb() {
    for (what, src) in chains(200_000) {
        let file = TempFile::new("far.phg", &src);
        let path = file.0.to_str().unwrap();
        for (verb, code) in [
            (&["check", path][..], 1),
            (&["format", "--check", path], 2),
            (&["run", path], 1),
        ] {
            let out = ends(&phg(verb, ""), code, &format!("{what}: {verb:?}"));
            assert!(
                out.contains("nests too deeply") || out.contains("copy too much code"),
                "{what}: {out}"
            );
        }
    }
}

/// Just inside the limits every walker behind the parser gets the whole tree.
#[test]
fn a_source_at_the_limits_is_walked_by_every_verb() {
    for (what, src) in chains(9_990).into_iter().take(8) {
        let file = TempFile::new("near.phg", &src);
        let path = file.0.to_str().unwrap();
        for verb in [
            &["check", path][..],
            &["format", path],
            &["transpile", path],
        ] {
            let code = phg(verb, "").status.code();
            assert!(matches!(code, Some(0..=2)), "{what}: {verb:?}: {code:?}");
        }
    }
    let sum = program(
        "",
        &format!("Output.printLine(\"{{1{}}}\");", " + 1".repeat(9_000)),
    );
    let ladder = program(
        "",
        &format!(
            "int x = 5; if (x == 0) {{ Output.printLine(\"0\"); }}{} else {{ Output.printLine(\"end\"); }}",
            " else if (x == 9) { Output.printLine(\"9\"); }".repeat(1_990)
        ),
    );
    for (src, want) in [(sum, "9001\n"), (ladder, "end\n")] {
        let file = TempFile::new("runs.phg", &src);
        let path = file.0.to_str().unwrap();
        for verb in [&["run", path][..], &["run", "--tree-walker", path]] {
            let out = phg(verb, "");
            assert_eq!(out.status.code(), Some(0), "{verb:?}");
            assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{verb:?}");
        }
    }
}

fn php_chains(n: usize) -> Vec<(&'static str, String)> {
    let of = |ret: &str, e: String| {
        format!("<?php function f(int $a, string $s): {ret} {{ return {e}; }}")
    };
    let f = |e: String| of("int", e);
    let top = |s: String| format!("<?php $a = 1; {s}");
    vec![
        ("add", f(format!("1{}", " + 1".repeat(n)))),
        ("concat", of("string", format!("$s{}", " . $s".repeat(n)))),
        ("member", f(format!("$a{}", "->a".repeat(n)))),
        (
            "elseif",
            top(format!(
                "if ($a == 0) {{ }}{}",
                " elseif ($a == 1) { }".repeat(n)
            )),
        ),
        (
            "else if",
            top(format!(
                "if ($a == 0) {{ }}{}",
                " else if ($a == 1) { }".repeat(n)
            )),
        ),
        ("assign", top(format!("{}1;", "$a = ".repeat(n)))),
        ("coalesce", f(format!("$a{}", " ?? $a".repeat(n)))),
        ("ternary", top(format!("$b = {}2;", "$a ? 1 : ".repeat(n)))),
        ("block", top(n_of(n, "{", "", "}"))),
        (
            "if without braces",
            top(format!("{}echo 1;", "if (1) ".repeat(n))),
        ),
        (
            "arrow function",
            top(format!("$f = {}1;", "fn() => ".repeat(n))),
        ),
        ("array", top(format!("$f = {};", n_of(n, "[", "1", "]")))),
        ("not", top(format!("$f = {}true;", "!".repeat(n)))),
        ("cast", top(format!("$f = {}1;", "(int)".repeat(n)))),
        ("new", top(format!("$f = {};", n_of(n, "new A(", "1", ")")))),
        (
            "doc type",
            format!(
                "<?php /** @param {} $x */ function f(array $x): void {{}}",
                n_of(n, "array<int, ", "int", ">")
            ),
        ),
    ]
}

#[test]
fn the_lifter_refuses_a_php_source_far_past_the_limits() {
    for (what, src) in php_chains(200_000) {
        let file = TempFile::new("far.php", &src);
        let out = phg(&["lift", file.0.to_str().unwrap()], "");
        let text = ends(&out, 1, what);
        assert!(text.contains("nests too deeply"), "{what}: {text}");
    }
}

/// 2,000 terms, which PHP runs, lift to a draft with 2,000 terms.
#[test]
fn an_ordinary_long_php_chain_lifts() {
    for (what, src) in php_chains(2_000).into_iter().take(5) {
        let file = TempFile::new("long.php", &src);
        let out = phg(&["lift", file.0.to_str().unwrap()], "");
        ends(&out, 0, what);
    }
}

fn framed(bodies: &[String]) -> String {
    bodies
        .iter()
        .map(|b| format!("Content-Length: {}\r\n\r\n{b}", b.len()))
        .collect()
}

fn json(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[test]
fn the_language_server_reads_deep_sources_and_answers_the_next_request() {
    let open = |src: &str| {
        framed(&[
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}".into(),
            format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":\
                 {{\"uri\":\"file:///tmp/deep.phg\",\"languageId\":\"phorj\",\"version\":1,\"text\":\"{}\"}}}}}}",
                json(src)
            ),
            "{\"jsonrpc\":\"2.0\",\"id\":77,\"method\":\"shutdown\"}".into(),
            "{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}".into(),
        ])
    };
    for n in [9_990, 200_000] {
        for (what, src) in chains(n).into_iter().take(9) {
            let out = ends(&phg(&["lsp"], &open(&src)), 0, &format!("{what} {n}"));
            assert!(out.contains("\"id\":77"), "{what}");
        }
    }
}

/// A debug session that runs the program to its end.
fn session() -> String {
    framed(&[
        "{\"seq\":1,\"type\":\"request\",\"command\":\"initialize\"}".into(),
        "{\"seq\":2,\"type\":\"request\",\"command\":\"launch\"}".into(),
        "{\"seq\":3,\"type\":\"request\",\"command\":\"configurationDone\"}".into(),
        // The session stops at the first statement; let it go on.
        "{\"seq\":4,\"type\":\"request\",\"command\":\"continue\",\"arguments\":{\"threadId\":1}}"
            .into(),
    ])
}

/// A deep recursion through deep nesting: each stays under its own limit, and their product does not fit
/// the tree-walker's stack (TREE-WALKER-STACK). It faults as a call past the depth limit does.
#[test]
fn a_deep_call_inside_deep_nesting_faults_in_the_tree_walker() {
    let down = |inner: &str| {
        program(
            &format!(
                "function down(int n): int {{ if (n == 0) {{ return 0; }} {inner} return 0; }}"
            ),
            "Output.printLine(\"deep {down(4000)}\");",
        )
    };
    let call = "return down(n - 1);";
    let shapes = [
        (
            "else if",
            format!(
                "if (n < 0) {{ return 1; }} {} else {{ {call} }}",
                "else if (n < 0) { return 1; } ".repeat(1_500)
            ),
        ),
        ("nested if", n_of(400, "if (n > 0) { ", call, " }")),
        (
            "long sum",
            format!("return down(n - 1){};", " + 1".repeat(5_000)),
        ),
        (
            "lambda",
            format!(
                "var f = function(int m): int => {}; return f(n - 1);",
                n_of(400, "(", "down(m)", " + 0)")
            ),
        ),
        (
            "task",
            format!(
                "if (n == 4000) {{ var t = spawn down(3999); return t.join(); }} {}",
                n_of(400, "if (n > 0) { ", call, " }")
            ),
        ),
    ];
    for (what, inner) in shapes {
        let file = TempFile::new(&format!("tw_{}.phg", what.replace(' ', "_")), &down(&inner));
        let path = file.0.to_str().unwrap();
        let out = phg(&["run", "--tree-walker", path], "");
        let text = ends(&out, 1, what);
        assert!(text.contains("stack overflow"), "{what}: {text}");
        let out = phg(&["debug", "--dap", path], &session());
        assert!(out.status.code().is_some(), "{what}: {}", out.status);
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("stack overflow"),
            "{what}"
        );
    }
}

/// A value as deep as the program likes: compared and freed without a stack frame per level; one that is
/// written out nests in the text too, and past the stack a native has that is a fault.
#[test]
fn a_value_nested_too_deep_to_write_is_a_fault() {
    let of = |imports: &str, last: &str| {
        let types = "enum L { Nil, Cons(int h, L t) }
class N { constructor(public int v, public N? next) {} }
function mk(int n): L { mutable L l = new L.Nil(); for (int i in 1..n) { l = new L.Cons(i, l); } return l; }
function mn(int n): N { mutable N l = new N(0, null); for (int i in 1..n) { l = new N(i, l); } return l; }";
        program(&format!("{imports}{types}"), last)
    };
    let json = "import Core.Json;\nfunction mj(int n): Json { mutable Json j = new Json.Null(); for (int i in 1..n) { j = new Json.Array([j]); } return j; }\n";
    let dump = "import Core.DebugModule;\nimport Core.DebugModule.Debug;\n";
    let same = "Output.printLine(\"deep {mk(400000) == mk(400000)} {mn(400000) == mn(400000)}\");";
    for (what, src, code) in [
        ("same", of("", same), 0),
        (
            "same json",
            program(
                json,
                "Output.printLine(\"deep {mj(400000) == mj(400000)}\");",
            ),
            0,
        ),
        (
            "json",
            program(json, "Output.printLine(Json.stringify(mj(400000)));"),
            1,
        ),
        (
            "pretty",
            program(json, "Output.printLine(Json.stringifyPretty(mj(400000)));"),
            1,
        ),
        (
            "dump",
            of(
                dump,
                "Output.printLine(\"x\"); discard Debug.dump(mk(400000));",
            ),
            1,
        ),
        (
            "dump class",
            of(
                dump,
                "Output.printLine(\"x\"); discard Debug.dump(mn(400000));",
            ),
            1,
        ),
    ] {
        let file = TempFile::new(&format!("value_{}.phg", what.replace(' ', "_")), &src);
        let path = file.0.to_str().unwrap();
        for verb in [&["run", path][..], &["run", "--tree-walker", path]] {
            let out = phg(verb, "");
            let text = ends(&out, code, &format!("{what} {verb:?}"));
            match code {
                0 => assert!(
                    !String::from_utf8_lossy(&out.stdout).contains("false"),
                    "{what}"
                ),
                _ => assert!(text.contains("stack overflow"), "{what}: {text}"),
            }
        }
    }
}

#[test]
fn the_debug_adapter_runs_an_ordinary_recursion_and_refuses_a_deep_source() {
    let session = session();
    let down = program(
        "function down(int n): int { if (n == 0) { return 0; } return 1 + down(n - 1); }",
        "Output.printLine(\"deep {down(3000)}\");",
    );
    let file = TempFile::new("down.phg", &down);
    let out = phg(&["debug", "--dap", file.0.to_str().unwrap()], &session);
    let text = ends(&out, 0, "down(3000)");
    assert!(text.contains("deep 3000"), "{text}");
    for (what, src) in chains(200_000).into_iter().take(9) {
        let file = TempFile::new("dap.phg", &src);
        let out = phg(&["debug", "--dap", file.0.to_str().unwrap()], &session);
        assert!(out.status.code().is_some(), "{what}: {}", out.status);
    }
}

/// The length is what another program wrote: never an allocation, never a panic.
#[test]
fn a_message_length_no_program_can_hold_ends_the_session() {
    let file = TempFile::new("len.phg", &program("", "Output.printLine(\"x\");"));
    let path = file.0.to_str().unwrap();
    for n in [
        "18446744073709551615",
        "9223372036854775807",
        "99999999999999999999",
        "-1",
    ] {
        let input = format!("Content-Length: {n}\r\n\r\n{{}}");
        for verb in [&["lsp"][..], &["debug", "--dap", path]] {
            let out = phg(verb, &input);
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(out.status.code().is_some(), "{verb:?} {n}: {}", out.status);
            assert!(
                err.contains("message") || err.contains("Content-Length"),
                "{verb:?} {n}: {err}"
            );
            assert!(!err.contains("panicked at"), "{verb:?} {n}: {err}");
        }
    }
}
