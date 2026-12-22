//! `E-CASE-ONLY-NAME-CLASH` (CASE-ONLY-NAME-CLASH, DEC-648 (a)): PHP names of classes, functions
//! and methods ignore ASCII letter case, so two declarations that differ only in case transpiled to
//! a file PHP refuses to load. Every pair below was a PHP fatal on 8.6.

use super::support::*;

fn clashes(src: &str) -> bool {
    errors_of(src)
        .iter()
        .any(|d| d.code == Some("E-CASE-ONLY-NAME-CLASH"))
}

#[test]
fn names_differing_only_in_case_are_refused() {
    for src in [
        "class Foo {} class FOO {} function main() -> void {}",
        "class Foo {} enum FOO { A } function main() -> void {}",
        "class Foo {} interface FOo {} function main() -> void {}",
        "class Foo {} trait FOO {} function main() -> void {}",
        "function fooBar() -> int { return 1; } function foobar() -> int { return 2; } function main() -> void {}",
        "class K { public function get() -> int { return 1; } public function gEt() -> int { return 2; } } function main() -> void {}",
        "class K { public static function mkA() -> int { return 1; } public function mka() -> int { return 2; } } function main() -> void {}",
        "trait T { public function run() -> void {} public function rUn() -> void {} } function main() -> void {}",
        "interface I { function run() -> void; function rUn() -> void; } function main() -> void {}",
        "enum Shape { Circle, CIRCLE } function main() -> void {}",
    ] {
        assert!(clashes(src), "{src} → got {:?}", errors_of(src));
    }
}

#[test]
fn distinct_names_and_case_sensitive_kinds_pass() {
    for src in [
        // A type and a function live in separate PHP tables.
        "function foo() -> int { return 1; } class Foo {} function main() -> void {}",
        // Overloads repeat one spelling.
        "function f(int x) -> int { return x; } function f(string s) -> int { return 1; } function main() -> void {}",
        // Fields and constants are case-sensitive in PHP.
        "class K { public const int A_B = 1; public const int A_b = 2; } function main() -> void {}",
    ] {
        assert!(!clashes(src), "{src} → got {:?}", errors_of(src));
    }
}
