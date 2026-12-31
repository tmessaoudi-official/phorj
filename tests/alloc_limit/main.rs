//! An allocation whose size the program chose, refused by the machine, ends the program with a clean
//! `out of memory` runtime fault on both native legs (DEC-778), never a process abort. Each program asks
//! for more than an address-space limit (`ulimit -v`) allows. The PHP leg stops with its own memory
//! fatal, a difference in message only.

#![cfg(all(unix, not(target_arch = "wasm32")))]

mod beside;
mod built;
#[cfg(feature = "database")]
mod outside;

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// The address space each program gets, in KiB: about 2 GB, under every size asked for below.
const LIMIT_KIB: u64 = 2_130_000;

/// The same for a program that fills its memory before it is stopped: less to write.
const SMALL_KIB: u64 = 930_000;

/// Run `body` (the statements of `main`) with `imports` on `leg`: (stdout, exit code, stderr).
fn run_limited(
    limit_kib: u64,
    tag: &str,
    imports: &[&str],
    body: &str,
    leg: Option<&str>,
) -> (String, i32, String) {
    run_limited_with("", limit_kib, tag, imports, body, leg)
}

/// The same with `tunables` for the C library.
fn run_limited_with(
    tunables: &str,
    limit_kib: u64,
    tag: &str,
    imports: &[&str],
    body: &str,
    leg: Option<&str>,
) -> (String, i32, String) {
    let dir = std::env::temp_dir().join(format!("phorj-alloc-limit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join(format!(
        "{tag}-{}.phg",
        leg.unwrap_or("vm").trim_start_matches('-')
    ));
    let imports: String = imports.iter().map(|m| format!("import {m};\n")).collect();
    std::fs::write(
        &file,
        format!(
            "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\n\
             import Core.Runtime.EntryKind;\n{imports}\
             #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n\
             Output.printLine(\"before\");\n{body}\n}}\n"
        ),
    )
    .expect("write program");
    let mut cmd = Command::new("sh");
    cmd.env("GLIBC_TUNABLES", tunables)
        .arg("-c")
        .arg(format!("ulimit -v {limit_kib} && exec \"$0\" \"$@\""))
        .arg(BIN)
        .arg("run");
    if let Some(flag) = leg {
        cmd.arg(flag);
    }
    let out = cmd.arg(&file).output().expect("run phg");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `body` faults with `out of memory` and exit code 1 on every native leg, output kept.
fn refuses(tag: &str, imports: &[&str], body: &str) {
    refuses_at(LIMIT_KIB, tag, imports, body);
}

fn refuses_at(limit_kib: u64, tag: &str, imports: &[&str], body: &str) {
    for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
        let (stdout, code, stderr) = run_limited(limit_kib, tag, imports, body, leg);
        let name = leg.unwrap_or("vm");
        assert_eq!(code, 1, "{tag} {name}: exit code; stderr: {stderr}");
        assert!(
            stderr.contains("out of memory")
                && !stderr.contains("panicked")
                && !stderr.contains("memory allocation of"),
            "{tag} {name}: {stderr}"
        );
        // The text to take apart is built: the refusal is of its parts.
        assert!(
            !stderr.contains("String.repeat(\"a,\"") && !stderr.contains("String.repeat(\"1,\"")
        );
        assert_eq!(stdout, "before\n", "{tag} {name}: output before the fault");
    }
}

#[test]
fn a_format_width_past_the_limit_is_refused() {
    let len = "Output.printLine(\"{String.length(s)}\");";
    refuses(
        "format-width",
        &["Core.String"],
        &format!("string s = String.format(\"%2147483646d\", [1]); {len}"),
    );
    refuses(
        "format-left",
        &["Core.String"],
        &format!("string s = String.format(\"%-2147483646s\", [\"é\"]); {len}"),
    );
    // Each directive fits; the text built from all of them does not.
    refuses(
        "format-sum",
        &["Core.String"],
        &format!(
            "string s = String.format(\"%1$0400000000d%1$0400000000d%1$0400000000d%1$0400000000d%1$0400000000d\", [1]); {len}"
        ),
    );
}

#[test]
fn a_number_format_past_the_limit_is_refused() {
    refuses(
        "number-format",
        &["Core.Math", "Core.String"],
        "Output.printLine(\"{String.length(Math.numberFormat(1.5, 4000000000))}\");",
    );
    refuses(
        "number-format-max",
        &["Core.Math", "Core.String"],
        "Output.printLine(\"{String.length(Math.numberFormat(-0.5, 9223372036854775807))}\");",
    );
}

#[test]
fn a_native_sized_by_a_number_past_the_limit_is_refused() {
    let len = |call: &str| format!("Output.printLine(\"{{String.length({call})}}\");");
    for (tag, call) in [
        ("repeat", "String.repeat(\"ab\", 2000000000)"),
        ("repeat-max", "String.repeat(\"ab\", 9223372036854775807)"),
        ("pad-left", "String.padLeft(\"a\", 4000000000, \"-\")"),
        ("pad-right", "String.padRight(\"a\", 4000000000, \"-=\")"),
        (
            "pad-max",
            "String.padRight(\"a\", 9223372036854775807, \"-=\")",
        ),
    ] {
        refuses(tag, &["Core.String"], &len(call));
    }
    for (tag, n) in [("fill", "1000000000"), ("fill-max", "9223372036854775807")] {
        refuses(
            tag,
            &["Core.List"],
            &format!("Output.printLine(\"{{List.length(List.fill(0, {n}))}}\");"),
        );
    }
    for n in ["4000000000", "9223372036854775807"] {
        refuses(
            "secure-bytes",
            &["Core.Random", "Core.Bytes"],
            &format!("Output.printLine(\"{{Bytes.length(Random.secureBytes({n}))}}\");"),
        );
    }
}

#[test]
fn a_native_that_multiplies_its_inputs_past_the_limit_is_refused() {
    let big = "string s = String.repeat(\"a \", 50000);\n";
    for (tag, call) in [
        ("join", "String.join(List.fill(s, 100000), \"\")"),
        ("join-separator", "String.join(List.fill(\"\", 100000), s)"),
        ("replace", "String.replace(s, \"a\", s)"),
        ("word-wrap", "String.wordWrap(s, 1, \"b{s}\", true)"),
    ] {
        let list = call.contains("List.");
        let imports: &[&str] = if list {
            &["Core.String", "Core.List"]
        } else {
            &["Core.String"]
        };
        refuses(
            tag,
            imports,
            &format!("{big}Output.printLine(\"{{String.length({call})}}\");"),
        );
    }
    refuses(
        "flatten",
        &["Core.List"],
        "Output.printLine(\"{List.length(List.flatten(List.fill(List.fill(0, 20000), 20000)))}\");",
    );
    refuses(
        "regex-replace",
        &["Core.String", "Core.Regex"],
        &format!(
            "{big}Output.printLine(\"{{String.length(Regex.replace(Regex.compile(\"a\"), s, s))}}\");"
        ),
    );
}

#[test]
fn a_text_doubled_past_the_limit_is_refused() {
    refuses(
        "concat",
        &["Core.String"],
        "mutable string s = \"abcdefgh\";\nfor (int i in 0..40) { s = s + s; }\n\
         Output.printLine(\"{String.length(s)}\");",
    );
    refuses(
        "interpolate",
        &["Core.String"],
        "mutable string s = \"abcdefgh\";\nfor (int i in 0..40) { s = \"{s}-{s}\"; }\n\
         Output.printLine(\"{String.length(s)}\");",
    );
    refuses(
        "bytes-concat",
        &["Core.Bytes"],
        "mutable bytes b = Bytes.fromString(\"abcdefgh\");\n\
         for (int i in 0..40) { b = Bytes.concat(b, b); }\nOutput.printLine(\"{Bytes.length(b)}\");",
    );
    refuses(
        "list-concat",
        &["Core.List"],
        "mutable List<int> xs = [1, 2, 3, 4];\n\
         for (int i in 0..40) { xs = List.concat(xs, xs); }\nOutput.printLine(\"{List.length(xs)}\");",
    );
}

/// A function the JIT compiles grows its texts in its own buffers.
#[test]
fn a_text_grown_in_compiled_code_is_refused() {
    for (tag, step) in [
        ("compiled-append", "s = s + big;"),
        ("compiled-interpolate", "s = \"{s}-{big}\";"),
    ] {
        refuses(
            tag,
            &["Core.String"],
            // The body closes `main` and leaves `grow` open for the closing brace of the program.
            &format!(
                "string big = String.repeat(\"a\", 40000000);\nint n = grow(big, 1);\n\
                 Output.printLine(\"{{grow(big, 100)}}\");\n}}\n\
                 function grow(string big, int n): int {{\nmutable string s = \"\";\n\
                 for (int i in 0..n) {{ {step} }}\nreturn String.length(s);"
            ),
        );
    }
}

#[test]
fn a_derived_key_past_the_limit_is_refused() {
    refuses(
        "pbkdf2",
        &["Core.Hash", "Core.Bytes"],
        "Output.printLine(\"{Bytes.length(Hash.pbkdf2(b\"pw\", b\"salt\", 1, 4000000000))}\");",
    );
}

/// What a program builds one small piece at a time is refused too, in whatever it keeps the pieces.
#[test]
fn a_collection_grown_past_the_limit_is_refused() {
    for (tag, module, start, step) in [
        (
            "map",
            "Core.Map",
            "Map<int, int> all = [0 => 0]",
            "all[i] = i;",
        ),
        (
            "map-text",
            "Core.Map",
            "Map<string, int> all = [\"\" => 0]",
            "all[\"{long}{i}\"] = i;",
        ),
        (
            "set",
            "Core.Set",
            "Set<string> all = Set.of([\"\"])",
            "all = Set.add(all, \"{long}{i}\");",
        ),
        (
            "list",
            "Core.List",
            "List<int> all = [0]",
            "all = List.append(all, i);",
        ),
        (
            "list-text",
            "Core.List",
            "List<string> all = [\"\"]",
            "all = List.append(all, \"{long}{i}\");",
        ),
        (
            "list-list",
            "Core.List",
            "List<List<int>> all = [[0]]",
            "all = List.append(all, [i, i, i, i]);",
        ),
        (
            "list-copy",
            "Core.List",
            "List<int> one = List.fill(0, 1000000);\nmutable List<List<int>> all = [one]",
            "mutable List<int> next = one; next[0] = i; all = List.append(all, next);",
        ),
    ] {
        refuses_at(
            SMALL_KIB,
            &format!("grown-{tag}"),
            &[module, "Core.String"],
            &format!("string long = String.repeat(\"x\", 200);\nmutable {start};\nfor (int i in 0..1000000000) {{ {step} }}"),
        );
    }
}

#[test]
fn objects_past_the_limit_are_refused() {
    refuses_at(
        SMALL_KIB,
        "grown-objects",
        &[],
        // The body closes `main` and leaves the class open for the closing brace of the program.
        "mutable Node? head = null;\nfor (int i in 0..1000000000) { head = new Node(i, head); }\n}\n\
         class Node { constructor(public int v, public Node? next) {}",
    );
}

/// A short text that stands for many values.
#[test]
fn a_text_taken_apart_past_the_limit_is_refused() {
    refuses_at(
        SMALL_KIB,
        "apart-split",
        &["Core.String"],
        "string s = String.repeat(\"a,\", 8000000);\nList<string> all = String.split(s, \",\");",
    );
    refuses_at(
        SMALL_KIB,
        "apart-regex",
        &["Core.String", "Core.Regex"],
        "string s = String.repeat(\"a,\", 8000000);\n\
         List<string> all = Regex.split(Regex.compile(\",\"), s);",
    );
    refuses_at(
        SMALL_KIB,
        "apart-json",
        &["Core.String", "Core.Json", "Core.Result"],
        "string s = \"[\" + String.repeat(\"1,\", 8000000) + \"1]\";\n\
         Json j = match (Json.parse(s)) { Result.Success(v) => v, Result.Failure(_) => new Json.Null() };\n\
         Output.printLine(match (j) { Json.Array(xs) => \"list\", default => \"\" });",
    );
    refuses_at(
        SMALL_KIB,
        "apart-json-equal",
        &["Core.String", "Core.Json", "Core.Result"],
        "string s = \"[\" + String.repeat(\"1,\", 8000000) + \"1]\";\n\
         Output.printLine(\"{parsed(s) == parsed(s)}\");\n}\n\
         function parsed(string s): Json {\nreturn match (Json.parse(s)) {\n\
         Result.Success(v) => v, Result.Failure(_) => new Json.Null() };",
    );
}

/// Each list holds the one before it twice: small in memory, endless as a text.
#[test]
fn a_json_text_past_the_limit_is_refused() {
    refuses(
        "json-text",
        &["Core.String", "Core.Json"],
        "mutable Json j = new Json.Int(12345678);\nfor (int i in 0..40) { j = new Json.Array([j, j]); }\n\
         Output.printLine(\"{String.length(Json.stringify(j))}\");",
    );
}
