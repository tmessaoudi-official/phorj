//! PHP transpiler tests — a method keeps its declared visibility in the generated PHP
//! (METHOD-VISIBILITY-PHP): a `private` or `protected` method was emitted bare, so PHP code
//! calling the generated classes could reach what the checker refuses.

use super::emit;
use crate::parser::Parser;
use crate::tokenizer::lex;

fn php(src: &str) -> String {
    let tokens = lex(src).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    emit(&prog, &crate::checker::Reified::default()).expect("emit")
}

#[test]
fn a_method_keeps_its_declared_visibility() {
    let out = php("open class A { private function p(): int { return 1; } \
             protected function q(): int { return 2; } \
             public function r(): int { return this.p() + this.q(); } \
             function t(): int { return 4; } \
             private static function u(): int { return 5; } } \
         function main(): void {}");
    assert!(out.contains("private function p(): int {"), "{out}");
    assert!(out.contains("protected function q(): int {"), "{out}");
    assert!(out.contains("private static function u(): int {"), "{out}");
    // Public and unmarked methods keep the bare form they always had.
    assert!(out.contains("\n    function r(): int {"), "{out}");
    assert!(out.contains("\n    function t(): int {"), "{out}");
}

#[test]
fn a_decomposed_class_keeps_its_methods_public() {
    // A decomposed class's body becomes a trait inside a child that does not extend it, so a
    // private `A.u()` or `other.p()` would run from the child's scope, where PHP refuses it.
    let out = php("open class A { private function p(): int { return 1; } \
             protected function q(): int { return 2; } \
             function r(): int { return this.p() + this.q(); } } \
         open class B { function b(): int { return 3; } } \
         class C extends A, B {} \
         function main(): void {}");
    assert!(out.contains("\n    function p(): int {"), "{out}");
    assert!(out.contains("\n    function q(): int {"), "{out}");
    assert!(!out.contains("private function"), "{out}");
}

#[test]
fn an_override_narrower_than_its_parent_keeps_the_parent_keyword() {
    // PHP refuses an override narrower than what it overrides; the checker accepts it.
    let out = php(
        "open class P { open public function w(): int { return 9; } \
             open protected function v(): int { return 3; } \
             open private function x(): int { return 1; } } \
         class Q extends P { private function w(): int { return 90; } \
             private function v(): int { return 30; } \
             private function x(): int { return 10; } } \
         function main(): void {}",
    );
    assert_eq!(out.matches("\n    function w(): int {").count(), 2, "{out}");
    assert_eq!(
        out.matches("protected function v(): int {").count(),
        2,
        "{out}"
    );
    // An `open private` method dispatches virtually on the native legs; PHP's private does not,
    // so both it and its override are emitted `protected`.
    assert_eq!(
        out.matches("protected function x(): int {").count(),
        2,
        "{out}"
    );
}

#[test]
fn an_overload_dispatcher_takes_the_widest_member_keyword() {
    let out = php("class M { private function m(int x): int { return x; } \
             public function m(string s): int { return 1; } } \
         function main(): void {}");
    assert!(out.contains("\n    function m(...$args)"), "{out}");
    assert!(
        out.contains("private function m__ovl_M_int(int $x)"),
        "{out}"
    );
}

#[test]
fn a_renamed_trait_method_takes_its_keyword_widened_against_the_class_ancestors() {
    let out = php("trait T { private function tp(): int { return 7; } } \
         trait T2 { private function tp(): int { return 9; } } \
         open class Z { open public function w(): int { return 1; } } \
         class Zc extends Z { use T; use T2; use T.tp; rename T2.tp as w; } \
         class Zd { use T; use T2; use T.tp; rename T2.tp as tq; } \
         function main(): void {}");
    assert!(out.contains("T2::tp as public w;"), "{out}");
    assert!(out.contains("T2::tp as private tq;"), "{out}");
}
