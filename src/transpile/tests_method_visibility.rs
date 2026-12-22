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
fn an_override_of_a_method_emitted_public_is_public_too() {
    // PHP refuses an override narrower than what it overrides. An attributed method is emitted
    // public whatever it declares, and so is one of a class decomposed for multiple inheritance.
    let out = php(
        "open class Sp { #[ToString] open protected function show(): string { return \"s\"; } } \
         class Sc extends Sp { protected function show(): string { return \"sc\"; } } \
         open class A { open protected function q(): int { return 2; } } \
         open class B {} \
         class C extends A, B { protected function q(): int { return 3; } } \
         function main(): void {}",
    );
    assert_eq!(
        out.matches("\n    function show(): string {").count(),
        2,
        "{out}"
    );
    assert!(!out.contains("protected function"), "{out}");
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
         open class Z { #[ToString] open protected function w(): string { return \"\"; } } \
         class Zc extends Z { use T; use T2; use T.tp; rename T2.tp as w; } \
         class Zd { use T; use T2; use T.tp; rename T2.tp as tq; } \
         function main(): void {}");
    assert!(out.contains("T2::tp as public w;"), "{out}");
    assert!(out.contains("T2::tp as private tq;"), "{out}");
}
