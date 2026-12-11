//! IFLET-GUARD-EXPONENTIAL — `phg format` keeps an if-let `when` guard.
//!
//! The guard used to be expanded by the parser into a nested `if` with a copied else-block, so the
//! formatter wrote that expansion back: the `when` disappeared and the else body appeared twice.

use super::tests::{assert_meaning_preserved, fmt};

#[test]
fn an_if_let_guard_survives_formatting() {
    let src = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
         function f(int? v): string {\n\
         if (var x = v when x > 2) { return \"big {x}\"; } else if (var y = v when y < 0) { return \"neg\"; } else { return \"other\"; }\n}\n\
         function g(int? v): int { if (var x = v when x > 0) { return x; } return 0; }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
         Output.printLine(\"{f(5)} {f(-1)} {f(1)} {f(null)} {g(3)} {g(-3)}\");\n}\n";
    let out = fmt(src);
    assert!(out.contains("if (var x = v when x > 2) {"), "{out}");
    assert!(out.contains("} else if (var y = v when y < 0) {"), "{out}");
    assert!(out.contains("if (var x = v when x > 0) {"), "{out}");
    assert_eq!(out.matches("\"other\"").count(), 1, "{out}");
    assert_eq!(fmt(&out), out, "not idempotent");
    assert_meaning_preserved(src);
}
