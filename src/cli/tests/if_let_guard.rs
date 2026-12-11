//! IFLET-GUARD-EXPONENTIAL — an if-let `when` guard is the node's own `guard` field, so every
//! enforcing pass of `check_and_expand` must visit it. These run the whole pipeline (`cmd_check`):
//! the import, casing and constructor passes never run in the checker's unit harness.

use super::super::*;

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n";
const MAIN: &str =
    "\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.printLine(\"{f(3)}\"); }\n";

fn rejects(body: &str, want: &str) {
    let err = cmd_check(&format!("{HEAD}{body}{MAIN}")).expect_err("must not check");
    assert!(err.contains(want), "expected `{want}`, got {err}");
}

#[test]
fn guard_rejects_a_non_bool_guard() {
    rejects(
        "function f(int? v): int { if (var x = v when x) { return 1; } return 0; }",
        "condition must be `bool`",
    );
}

#[test]
fn guard_rejects_an_unimported_fault_intrinsic() {
    rejects(
        "function f(int? v): int { if (var x = v when x > todo(\"later\")) { return 1; } return 0; }",
        "E-UNIMPORTED",
    );
}

#[test]
fn guard_rejects_a_bare_injected_type() {
    rejects(
        "function f(int? v): int { if (var x = v when new Router() != null) { return 1; } return 0; }",
        "E-INJECTED-TYPE-BARE",
    );
}

#[test]
fn guard_rejects_a_badly_cased_lambda_parameter() {
    rejects(
        "function f(int? v): int { if (var x = v when (function(int Bad_Name) => Bad_Name > 0)(x)) { return 1; } return 0; }",
        "E-NAME-CASE",
    );
}

#[test]
fn guard_rejects_a_field_read_before_the_constructor_sets_it() {
    rejects(
        "class C { int n; int m = 0; constructor(int? o) { if (var a = o when this.n > a) { } this.n = 1; } }\nfunction f(int? v): int { return new C(v).m; }",
        "E-FIELD-READ-BEFORE-INIT",
    );
}

#[test]
fn guard_rejects_the_binding_read_in_the_else_scope() {
    rejects(
        "function f(int? v): int { if (var x = v when x > 0) { return 1; } return x; }",
        "E-UNKNOWN-IDENT",
    );
}

/// A long guarded `else if` chain checks in linear time (each link was a copy of the rest before).
#[test]
fn a_thirty_link_guarded_chain_checks() {
    let mut body = String::from("function f(int? v): int {\n");
    for i in 0..30 {
        let kw = if i == 0 { "    if" } else { " else if" };
        body.push_str(&format!(
            "{kw} (var x{i} = v when x{i} > {i}) {{ return {i}; }}"
        ));
    }
    body.push_str(" else { return -1; }\n}");
    cmd_check(&format!("{HEAD}{body}{MAIN}")).expect("checks");
}
