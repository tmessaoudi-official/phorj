//! `PHORJ_JIT_EXPLAIN` names the calls and the loops native code started and gave back to the VM. The output is the
//! same either way, so without these lines the time lost shows nowhere.
#![cfg(feature = "jit")]

use std::process::Command;

/// Runs `functions` and `main` with the report on: stdout and stderr.
fn explained(tag: &str, module: &str, functions: &str, main: &str) -> (String, String) {
    let dir = std::env::temp_dir().join(format!("phorj-redo-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    let imports = match module {
        "" => String::new(),
        _ => format!("import Core.{module};\n"),
    };
    let src = format!(
        "package Main;\nimport Core.Output;\n{imports}import Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n{functions}\n#[Entry(kind: EntryKind.Cli)]\n\
         function main(): void {{\n{main}\n}}\n"
    );
    std::fs::write(&file, src).expect("write program");
    let mut run = Command::new(env!("CARGO_BIN_EXE_phg"));
    let out = run
        .env("PHORJ_JIT_EXPLAIN", "1")
        .arg("run")
        .arg(&file)
        .output()
        .expect("run phg");
    let _ = std::fs::remove_dir_all(&dir);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The lines about a call or a loop given back.
fn given_back(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|l| l.contains(" back to the VM"))
        .collect()
}

const GROW: &str =
    "function grow(int n): int { mutable Set<int> s = Set.of([0]); mutable int i = 1; \
    while (i < n) { s = Set.union(s, Set.of([i])); i = i + 1; } return Set.size(s); }";

#[test]
fn a_call_that_runs_out_of_room_for_sets_is_named_the_first_and_the_tenth_time() {
    let main = "mutable int t = 0; for (int i in 0..12) { t = t + grow(4000); } Output.printLine(\"{t}\");";
    let (out, err) = explained("sets", "Set", GROW, main);
    assert_eq!(out, "48000\n", "{err}");
    assert_eq!(
        given_back(&err),
        [
            "phg: jit gave a call of `grow` back to the VM (1 so far) — no room left for its sets",
            "phg: jit gave a call of `grow` back to the VM (10 so far) — no room left for its sets",
        ]
    );
}

#[test]
fn a_call_that_faults_is_named_with_the_general_cause() {
    let over =
        "function over(int n): int { mutable int i = 1; while (i > 0) { i = i * n; } return i; }";
    let (_, err) = explained("fault", "", over, "Output.printLine(\"{over(3)}\");");
    assert!(err.contains("integer overflow"), "{err}");
    assert_eq!(
        given_back(&err),
        ["phg: jit gave a call of `over` back to the VM (1 so far) — an exception, a fault, an overflow or a case native code does not take"]
    );
}

/// Lists take half of the space at most: the call that asks for more stops with the other half free.
#[test]
fn a_call_whose_lists_no_longer_fit_says_that_the_space_is_used_up() {
    let fifty = vec!["i"; 50].join(", ");
    let rows = format!(
        "function rows(int n): int {{ mutable int t = 0; mutable int i = 0; \
         while (i < n) {{ List<List<int>> r = [[{fifty}], [{fifty}]]; t = t + r[i % 2][7]; i = i + 1; }} return t; }}"
    );
    let (out, err) = explained("slots", "", &rows, "Output.printLine(\"{rows(200)}\");");
    assert_eq!(out, "19900\n", "{err}");
    let lines = given_back(&err);
    assert!(!lines.is_empty(), "{err}");
    for line in lines {
        assert!(
            line.ends_with("little or no space is left for its lists and maps"),
            "{line}"
        );
    }
}

#[test]
fn a_loop_entered_with_other_types_is_named_once() {
    let main = "mutable List<int> xs = [1, 2, 3]; mutable int t = 0;\nfor (int k in 0..4) { mutable int i = 0;\n\
        while (i < 20000) { t = t + i % 3 + List.length(xs); i = i + 1; }\nxs = new List<int>(); }\n\
        Output.printLine(\"{t}\");";
    let (out, err) = explained("types", "List", "", main);
    assert_eq!(out, "139996\n", "{err}");
    assert_eq!(
        given_back(&err),
        ["phg: jit gave the loop at line 11 of `main` back to the VM — entered with other types"]
    );
}

#[test]
fn calls_with_null_are_named_for_each_function() {
    let or = "function orElse(int? n): int { return n ?? 100; }\nfunction orOne(int? n): int { return n ?? 1; }";
    let main = "int? none = null; mutable int t = orElse(1) + orElse(2) + orOne(1) + orOne(2);\n\
        for (int i in 0..12) { t = t + orElse(none) + orOne(none); }\nOutput.printLine(\"{t}\");";
    let (out, err) = explained("null", "", or, main);
    assert_eq!(out, "1218\n", "{err}");
    let lines: Vec<&str> = err.lines().filter(|l| l.contains("`null`")).collect();
    assert_eq!(
        lines,
        [("orElse", 1), ("orOne", 1), ("orElse", 10), ("orOne", 10)].map(|(name, n)| format!(
            "phg: jit leaves a call of `{name}` to the VM: an argument is `null` ({n} so far)"
        ))
    );
}

#[test]
fn a_program_that_stays_native_is_not_named() {
    let (out, err) = explained("native", "Set", GROW, "Output.printLine(\"{grow(300)}\");");
    assert_eq!(
        (out.as_str(), given_back(&err).len()),
        ("300\n", 0),
        "{err}"
    );
}
