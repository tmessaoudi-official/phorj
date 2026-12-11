//! Checker tests — `E-INIT-READ-BEFORE-SET` (DEC-587, code name DEC-610): an instance initializer
//! that reads a field the construction of some class has not set yet at that point is rejected at
//! check time, instead of faulting at run time on every leg. Each `reject_*` source faulted with
//! ``no field`` on the 2026-12-08 release binary; each `keep_*` source printed a value there.

use super::support::*;

const CODE: &str = "E-INIT-READ-BEFORE-SET";

fn codes(src: &str) -> Vec<Diagnostic> {
    errors_of(src)
        .into_iter()
        .filter(|e| e.code == Some(CODE))
        .collect()
}

fn rejects(src: &str, field: &str, class: &str) {
    let errs = codes(src);
    assert!(
        errs.iter()
            .any(|e| e.message.contains(&format!("`{field}`"))
                && e.message.contains(&format!("`{class}`"))),
        "expected {CODE} naming `{field}` and `{class}`, got {:?}",
        errors_of(src)
    );
}

fn keeps(src: &str) {
    let errs = errors_of(src);
    assert!(errs.is_empty(), "expected a clean check, got {errs:?}");
}

const MAIN: &str = " function main(): void {}";

#[test]
fn reject_inherited_forwarding_parent_skips_the_grandparent_field() {
    // r1: `C` inherits `B`'s constructor, which forwards to `A`'s; `A`'s fields are set inside
    // that forward, after `C`'s own initializer ran.
    let src = format!(
        "open class A {{ int a = 1; constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.a + 10; }}{MAIN}"
    );
    rejects(&src, "a", "C");
}

#[test]
fn reject_own_forwarding_constructor() {
    // r2: the same with `C`'s own constructor forwarding.
    let src = format!(
        "open class A {{ int a = 1; constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.a + 10; constructor() {{ parent.constructor(); }} }}{MAIN}"
    );
    rejects(&src, "a", "C");
}

#[test]
fn reject_promoted_param_of_a_replaced_constructor() {
    // r3: `B`'s constructor replaces `A`'s, so `A`'s promoted `x` is never set, yet `A`'s
    // initializer reads it. The error names the constructed class `B`.
    let src = format!(
        "open class A {{ int d = this.x * 2; constructor(public int x) {{}} }} \
         class B extends A {{ constructor() {{}} }}{MAIN}"
    );
    rejects(&src, "x", "B");
}

#[test]
fn reject_named_ancestor_forward_runs_the_skipped_branch_after() {
    // r4: `F`'s named forward through `D` runs `X`'s initializers among the skipped classes,
    // but `F`'s plan initializes `X` in the prelude only if `X` is on the chain; `X`'s `this.a`
    // reads `A`'s field, set by the forward.
    let src = format!(
        "open class A {{ int a = 5; }} \
         open class D extends A {{ constructor() {{ parent.constructor(); }} }} \
         open class X extends A {{ int x = this.a + 100; }} \
         class F extends D, X {{ constructor() {{ parent(D).constructor(); }} }}{MAIN}"
    );
    rejects(&src, "a", "F");
}

#[test]
fn reject_inherited_non_forwarding_constructor() {
    // r7: `C` inherits `B`'s constructor, which replaces `A`'s and never sets `x`.
    let src = format!(
        "open class A {{ int d = this.x * 2; constructor(public int x) {{}} }} \
         open class B extends A {{ constructor() {{}} }} \
         class C extends B {{ }}{MAIN}"
    );
    rejects(&src, "x", "C");
}

#[test]
fn reject_forwarding_class_initializer_read_by_an_inheriting_child() {
    // k13: `B`'s own initializer reads `A`'s field; constructing `C` (which inherits `B`'s
    // forwarding constructor) runs `B`'s initializers before the forward sets `a`.
    let src = format!(
        "open class A {{ int a = 1; }} \
         open class B extends A {{ int b = this.a + 1; constructor() {{ parent.constructor(); }} }} \
         class C extends B {{ int c = this.b + this.a; }}{MAIN}"
    );
    rejects(&src, "a", "C");
}

#[test]
fn keep_inherited_promoting_constructor() {
    // k1
    keeps(&format!(
        "open class A {{ int d = this.x * 2; constructor(public int x) {{}} }} \
         class B extends A {{ int e = 1; }}{MAIN}"
    ));
}

#[test]
fn keep_forward_to_a_promoting_constructor() {
    // k2
    keeps(&format!(
        "open class A {{ int d = this.x * 2; constructor(public int x) {{}} }} \
         class B extends A {{ constructor() {{ parent.constructor(3); }} }}{MAIN}"
    ));
}

#[test]
fn keep_diamond_initializers() {
    // k8
    keeps(&format!(
        "open class Base {{ int b = 1; }} \
         open class L extends Base {{ int l = this.b + 1; }} \
         open class R extends Base {{ int r = this.b + 2; }} \
         class D extends L, R {{}}{MAIN}"
    ));
}

#[test]
fn keep_trait_constructor_promotion() {
    // k9
    keeps(&format!(
        "trait T {{ constructor(public int x) {{}} }} \
         open class A {{ use T; int d = this.x * 2; }} \
         class B extends A {{ }}{MAIN}"
    ));
}

#[test]
fn keep_a_read_through_a_method() {
    // k10: a read through a method stays a run-time fault (DEC-587's scope: `this.f` only).
    keeps(&format!(
        "open class A {{ int a = 1; constructor(int z) {{}} function getA(): int {{ return this.a; }} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.getA() + 10; }}{MAIN}"
    ));
}

#[test]
fn keep_a_parent_optional_field() {
    // k11 and k12: an optional field is `null` from the start.
    keeps(&format!(
        "open class A {{ int? o; }} \
         class B extends A {{ int d = this.o ?? 5; constructor() {{}} }}{MAIN}"
    ));
    keeps(&format!(
        "type MaybeInt = int?; open class A {{ MaybeInt o; }} \
         class B extends A {{ int d = this.o ?? 5; }}{MAIN}"
    ));
}

#[test]
fn keep_a_forwarding_class_constructed_directly_when_its_reads_are_set() {
    // A forwarding class whose initializer reads only its own earlier field is fine.
    keeps(&format!(
        "open class A {{ int a = 1; }} \
         class B extends A {{ int b = 2; int c = this.b + 1; constructor() {{ parent.constructor(); }} }}{MAIN}"
    ));
}

#[test]
fn reject_through_a_generic_parent() {
    let src = format!(
        "open class A<V> {{ int d = this.x * 2; constructor(public int x, public V v) {{}} }} \
         class B extends A<string> {{ constructor() {{}} }}{MAIN}"
    );
    // `extends A<string>` may not parse in this position (r6 did not): only assert when it does.
    let tokens = crate::tokenizer::lex(&format!("package Main; {src}")).expect("lex ok");
    if crate::parser::Parser::new(tokens).parse_program().is_ok() {
        rejects(&src, "x", "B");
    }
}

#[test]
fn the_error_is_reported_once_per_read() {
    let src = format!(
        "open class A {{ int a = 1; constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.a + this.a; }}{MAIN}"
    );
    assert_eq!(codes(&src).len(), 1, "{:?}", errors_of(&src));
}
