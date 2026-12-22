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

/// `one()` keeps an initializer from being a constant, which applies before every constructor.
const MAIN: &str = " function one(): int { return 1; } function main(): void {}";

#[test]
fn reject_inherited_forwarding_parent_skips_the_grandparent_field() {
    // r1: `C` inherits `B`'s constructor, which forwards to `A`'s; `A`'s fields are set inside
    // that forward, after `C`'s own initializer ran.
    let src = format!(
        "open class A {{ int a = one(); constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.a + 10; }}{MAIN}"
    );
    rejects(&src, "a", "C");
}

#[test]
fn reject_own_forwarding_constructor() {
    // r2: the same with `C`'s own constructor forwarding.
    let src = format!(
        "open class A {{ int a = one(); constructor(int z) {{}} }} \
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
    // r4: constructing `F` runs `X`'s initializer, which reads `A`'s `a`, before the named
    // forward `parent(D).constructor()` sets it.
    let src = format!(
        "open class A {{ int a = one(); }} \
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
        "open class A {{ int a = one(); }} \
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
fn reject_through_a_generic_child() {
    // g1: a generic class's constructor replaces its parent's, which promoted `x`.
    let src = format!(
        "open class A {{ int d = this.x * 2; constructor(public int x) {{}} }} \
         class B<V> extends A {{ constructor(public V v) {{}} }}{MAIN}"
    );
    rejects(&src, "x", "B");
}

#[test]
fn reject_an_immutable_read_after_an_escape() {
    // e1: `this.helper()` may set only `mutable` fields (an immutable one is assigned only in its
    // own class's constructor, DEC-524), so `this.a` is still unset when `c` reads it.
    let src = format!(
        "open class A {{ int a = one(); constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c0 = this.helper(); int c = this.a + 10; \
         function helper(): int {{ return 0; }} }}{MAIN}"
    );
    rejects(&src, "a", "C");
}

#[test]
fn keep_a_mutable_read_after_an_escape() {
    // m1: the escaped method may set the `mutable` field (here it does: the run prints 13).
    keeps(&format!(
        "open class A {{ mutable int a = 1; constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c0 = this.helper(); int c = this.a + 10; \
         function helper(): int {{ this.a = 3; return 0; }} }}{MAIN}"
    ));
}

#[test]
fn keep_reads_after_a_forward_that_may_run() {
    // n1: a forward in an `if` may run, so what it sets stays set for the rest of the body; `K`
    // is abstract, so its own construction (which would read `a` early) is never judged. The run
    // prints 2.
    keeps(&format!(
        "open class A {{ int a = 1; }} \
         abstract class K extends A {{ int k = this.a + 1; constructor() {{ parent.constructor(); }} }} \
         class L extends A, K {{ constructor(bool f) {{ \
         if (f) {{ parent(A).constructor(); }} else {{ parent(A).constructor(); }} \
         parent(K).constructor(); }} }}{MAIN}"
    ));
}

#[test]
fn an_escape_cannot_set_an_immutable_field() {
    // The premise of the escape rule (DEC-524): a method, or a subclass's constructor, cannot assign
    // an immutable field, so after `this` escapes only the `mutable` fields may have been set.
    for src in [
        format!("class C {{ int a = 1; function h(): int {{ this.a = 5; return 0; }} }}{MAIN}"),
        format!("open class A {{ int a = 1; }} class C extends A {{ constructor() {{ this.a = 2; }} }}{MAIN}"),
    ] {
        assert!(
            errors_of(&src)
                .iter()
                .any(|e| e.code == Some("E-ASSIGN-IMMUTABLE")),
            "expected E-ASSIGN-IMMUTABLE, got {:?}",
            errors_of(&src)
        );
    }
}

#[test]
fn keep_reads_a_hook_may_have_set() {
    // A hook runs code with `this` like a method does. hk1: the get hook `k` sets `m` before
    // `this.m` is read (prints 3). hk2: construction writes `B`'s initializer `w = 7` through
    // `C`'s set hook (DEC-571), which sets `m` (prints 8). hk3: the same for a promoted
    // parameter (prints 7).
    for src in [
        "open class A { mutable int m = 0; constructor(int z) {} } \
         open class B extends A { constructor() { parent.constructor(5); } } \
         class C extends B { int c = this.k + this.m; int k { get => this.setm(); } \
         function setm(): int { this.m = 3; return 0; } }",
        "open class A { mutable int m = 0; constructor(int z) {} } \
         open class B extends A { int w = 7; constructor() { parent.constructor(5); } } \
         class C extends B { int w { get => this.m; set(int x) { this.m = x; } } int c = this.m + 1; }",
        "open class G { mutable int m = 0; } \
         abstract class A extends G { int a = this.m + 1; constructor(public int w) { parent.constructor(); } } \
         class C extends A { int w { get => this.m; set(int x) { this.m = x; } } \
         constructor() { parent.constructor(6); } }",
    ] {
        keeps(&format!("{src}{MAIN}"));
    }
}

#[test]
fn keep_an_escape_in_a_forward_argument() {
    // h1: a forward's arguments run before the forward, so `this.h()` may set the `mutable` `m`
    // before `A`'s initializer reads it. The run prints 6.
    keeps(&format!(
        "open class G {{ mutable int m = 0; }} \
         abstract class A extends G {{ int a = this.m + 1; constructor(int z) {{ parent.constructor(); }} }} \
         class C extends A {{ constructor() {{ parent.constructor(this.h()); }} \
         function h(): int {{ this.m = 5; return 0; }} }}{MAIN}"
    ));
}

#[test]
fn reject_a_child_of_an_abstract_class_that_reads_early() {
    // a1: the abstract `K` itself is not judged, but its child `L` inherits the early read.
    let src = format!(
        "open class A {{ int a = one(); }} \
         abstract class K extends A {{ int k = this.a + 1; constructor() {{ parent.constructor(); }} }} \
         class L extends K {{ int l = 2; }}{MAIN}"
    );
    rejects(&src, "a", "L");
}

#[test]
fn the_error_is_reported_once_per_read() {
    let src = format!(
        "open class A {{ int a = one(); constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.a + this.a; }}{MAIN}"
    );
    assert_eq!(codes(&src).len(), 1, "{:?}", errors_of(&src));
}

#[test]
fn keep_a_read_of_a_constant_set_before_the_constructors() {
    // The same shape as `reject_own_forwarding_constructor`: a constant applies first, so `a` is set.
    keeps(&format!(
        "open class A {{ int a = 1; constructor(int z) {{}} }} \
         open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
         class C extends B {{ int c = this.a + 10; }}{MAIN}"
    ));
}
