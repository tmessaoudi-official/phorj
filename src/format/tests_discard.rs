//! `discard (` is a call and `discard !(` an unwrapped variable: the statement is printed with no parentheses there.

use super::tests::{assert_idempotent, assert_meaning_preserved, fmt};

#[test]
fn a_dropped_value_is_printed_so_that_it_reads_back() {
    let print = |s: &str| {
        format!(
            "package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
class P {{ constructor(public bool on) {{}} function b(): bool {{ Output.print(\")b\"); return this.on; }} }}
function count(string s): int {{ return s.length(); }}
function t(): bool {{ Output.print(\"t(\"); return true; }}
function all(bool a, bool b, bool c): bool {{ return a && b && c; }}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{ {s} }}
"
        )
    };
    for (written, printed) in [
        ("!!t()", "!!t()"),
        ("!!!t()", "!!(!t())"),
        ("!!(t() && t())", "!!(t() && t())"),
        ("!!t() && t()", "!!t() && t()"),
        ("!new P(true).b()", "!new P(true).b()"),
        ("!\"a\".contains(\"a\")", "!\"a\".contains(\"a\")"),
        ("-(1 + 2)", "-(1 + 2)"),
        ("!match (1) { default => t() }", "!match (1) {"),
        ("match (1) { default => t() } && t()", "match (1) {"),
        ("!if (t()) { t() } else { false }", "!if (t())"),
        ("if (t()) { t() } else { false } && t()", "if (t())"),
        (
            "if (t()) { \"a)\" } else { \"b\" }.length()",
            "if (t())",
        ),
        (
            "!!all(new P(true).b(), new P(false).b(), all(new P(true).b(), new P(true).b(), new P(true).b()))",
            "!!all(",
        ),
    ] {
        let src = print(&format!("discard {written};"));
        assert_meaning_preserved(&src);
        assert_idempotent(&src);
        let out = fmt(&src);
        assert!(out.contains(&format!("discard {printed}")), "{written}: {out}");
    }
}
