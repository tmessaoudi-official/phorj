//! An allocation whose size the program chose, refused by the machine, ends the program with a clean
//! `out of memory` runtime fault on both native legs (DEC-778), never a process abort. Each program asks
//! for more than an address-space limit (`ulimit -v`) allows. The PHP leg stops with its own memory
//! fatal, a difference in message only.

#![cfg(all(unix, not(target_arch = "wasm32")))]

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// The address space each program gets, in KiB: about 2 GB, under every size asked for below.
const LIMIT_KIB: u64 = 2_000_000;

/// Run `body` (the statements of `main`) with `imports` on `leg`: (stdout, exit code, stderr).
fn run_limited(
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
    cmd.arg("-c")
        .arg(format!("ulimit -v {LIMIT_KIB} && exec \"$0\" \"$@\""))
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
    for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
        let (stdout, code, stderr) = run_limited(tag, imports, body, leg);
        let name = leg.unwrap_or("vm");
        assert_eq!(code, 1, "{tag} {name}: exit code; stderr: {stderr}");
        assert!(
            stderr.contains("out of memory")
                && !stderr.contains("panicked")
                && !stderr.contains("memory allocation of"),
            "{tag} {name}: {stderr}"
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
        &format!("string s = String.format(\"%2147483647d\", [1]); {len}"),
    );
    refuses(
        "format-left",
        &["Core.String"],
        &format!("string s = String.format(\"%-2147483647s\", [\"é\"]); {len}"),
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
