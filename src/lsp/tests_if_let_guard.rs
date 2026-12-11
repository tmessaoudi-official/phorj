//! IFLET-GUARD-EXPONENTIAL — the editor sees an if-let `when` guard as one node with its own
//! `guard` field: a use of the binding inside the guard resolves to the binding (Invariant 17), and
//! a non-`bool` guard publishes the same diagnostic `phg check` reports.

use super::tests::{did_open, req_at};
use super::*;

const SRC: &str = "package Main;
function f(int? v): int {
    if (var x = v when x > 2) { return x; }
    return 0;
}
";

#[test]
fn definition_on_a_binding_used_in_the_guard_jumps_to_the_binding() {
    let mut s = Server::default();
    s.handle(&did_open("file:///x.phg", SRC));
    // line 2: `x` in `when x > 2` (char 23) and `x` in `return x;` (char 39) name the same binding
    // (an if-let binding is located at its `if` statement, line 2).
    let in_guard = s.handle(&req_at("definition", 2, 23)).remove(0);
    let in_then = s.handle(&req_at("definition", 2, 39)).remove(0);
    assert!(in_guard.contains("\"line\":2"), "{in_guard}");
    assert_eq!(in_guard, in_then);
}

#[test]
fn a_non_bool_guard_publishes_the_check_diagnostic() {
    let mut s = Server::default();
    let out = s
        .handle(&did_open(
            "file:///x.phg",
            "package Main;\nfunction f(int? v): int { if (var x = v when x) { return 1; } return 0; }\n",
        ))
        .remove(0);
    assert!(out.contains("condition must be `bool`"), "{out}");
}
