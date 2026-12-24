//! Programs the generated PHP used to answer differently from the interpreter and the VM, by area. Every
//! check runs the three legs and compares the output, and for a fault the text too.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

mod call_forms;
mod class_shapes;
mod composed_consts;
mod constructor_fields;
mod empty_value;
mod natives;
mod regex_repeats;
mod renamed_methods;
mod rethrow;
mod same_names;
mod text_distance;
mod variance;

/// A program: the imports, the declarations, then `main`'s body.
fn program(imports: &[&str], types: &str, main: &str) -> String {
    let imports: String = imports.iter().map(|m| format!("import {m};\n")).collect();
    format!(
        "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n{imports}{types}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ {main} }}\n"
    )
}

/// Run generated PHP: what it prints on each stream, and whether it ended well. `None` when there is no PHP
/// to ask.
fn php_run(code: &str) -> Option<(String, String, bool)> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let code = code.trim_start_matches("<?php");
    let args = ["-n", "-d", "display_errors=stderr", "-r"];
    match Command::new(&php).args(args).arg(code).output() {
        Ok(o) => Some((
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
            o.status.success(),
        )),
        Err(e) => {
            assert!(
                std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
                "php required but not found: {e}"
            );
            None
        }
    }
}

/// Every leg prints `want` and ends well, PHP with no warning.
fn agrees(src: &str, want: &str) {
    assert_eq!(cmd_treewalk(src).expect("tree-walker"), want, "{src}");
    assert_eq!(cmd_run(src).expect("VM"), want, "{src}");
    if let Some(got) = php_run(&cmd_transpile(src).expect("transpiles")) {
        assert_eq!(got, (want.to_string(), String::new(), true), "PHP: {src}");
    }
}

/// Every leg stops with `fault`.
fn faults(src: &str, fault: &str) {
    for (leg, r) in [("tree-walker", cmd_treewalk(src)), ("VM", cmd_run(src))] {
        let e = r.expect_err(leg);
        assert!(e.contains(fault), "{leg}: {e}\n{src}");
    }
    if let Some((out, err, ok)) = php_run(&cmd_transpile(src).expect("transpiles")) {
        assert!(!ok && err.contains(fault), "PHP: {out}{err}\n{src}");
    }
}

/// PHP cannot carry the program, so writing it is refused with `why`; the native legs run it.
fn refused(src: &str, why: &str) {
    cmd_treewalk(src).expect("tree-walker");
    cmd_run(src).expect("VM");
    let e = cmd_transpile(src).expect_err("refused");
    assert!(e.contains(why), "{e}");
}
