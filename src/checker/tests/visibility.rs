//! Checker tests — member visibility enforcement (Wave 1.1).
//!
//! `private`/`protected` on instance fields, promoted ctor params, and methods is now enforced by
//! the checker (not just emitted to PHP), so `interp ≡ VM ≡ transpiled PHP` all agree: an out-of-scope
//! access is rejected up front instead of passing on the Phorj backends and throwing in PHP.

use super::support::*;

fn has(src: &str, code: &str) -> bool {
    errors_of(src).iter().any(|e| e.code == Some(code))
}

// ── instance fields ──────────────────────────────────────────────────────────────────────────

#[test]
fn external_private_field_read_is_error() {
    let src = "class C { constructor(private int secret) {} } \
               function main() -> void { var c = new C(5); var x = c.secret; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn external_public_field_read_is_ok() {
    let src = "class C { constructor(public int val) {} } \
               function main() -> void { var c = new C(5); var x = c.val; }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn internal_private_field_read_via_this_is_ok() {
    let src = "class C { constructor(private int secret) {} \
                         function get() -> int { return this.secret; } } \
               function main() -> void { var c = new C(5); var x = c.get(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn external_private_field_write_is_error() {
    let src = "class C { constructor(private mutable int secret) {} } \
               function main() -> void { var c = new C(5); c.secret = 9; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn external_with_private_field_is_error() {
    // `obj with { f = e }` lowers to PHP `clone($o, ["f" => e])`, which PHP enforces visibility on
    // (`Cannot access private property`) — so an external override of a private field must be rejected.
    let src = "class C { constructor(private int secret) {} } \
               function main() -> void { var c = new C(5); var d = c with { secret = 9 }; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn external_with_public_field_is_ok() {
    let src = "class C { constructor(public int val) {} } \
               function main() -> void { var c = new C(5); var d = c with { val = 9 }; }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

// ── methods ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn external_private_method_call_is_error() {
    let src = "class C { private function secret() -> int { return 1; } } \
               function main() -> void { var c = new C(); var x = c.secret(); }";
    assert!(has(src, "E-METHOD-VISIBILITY"), "{:?}", errors_of(src));
}

/// PARENT-CALL-SKIPS-VISIBILITY: `parent.m()` reached a parent's `private` method (and every leg ran
/// it, the transpiled PHP included, since methods are emitted without their visibility). A `protected`
/// or public parent method stays reachable.
#[test]
fn parent_call_to_a_private_method_is_error() {
    let src = "open class A { private function m() -> int { return 1; } protected function p() -> int { return 2; } function q() -> int { return 3; } } \
               class B extends A { function go() -> int { return parent.m(); } } \
               function main() -> void { var x = new B().go(); }";
    assert!(has(src, "E-METHOD-VISIBILITY"), "{:?}", errors_of(src));
    let ok = "open class A { private function m() -> int { return 1; } protected function p() -> int { return 2; } function q() -> int { return 3; } } \
              class B extends A { function go() -> int { return parent.p() + parent.q(); } } \
              function main() -> void { var x = new B().go(); }";
    assert!(errors_of(ok).is_empty(), "{:?}", errors_of(ok));
}

/// PARENT-CALL-PROTECTED-TRAIT: a trait's method belongs to the class that `use`s it, so a parent's
/// `protected` one is reachable through `parent.m()` and its `private` one is not.
#[test]
fn parent_call_reaches_a_protected_trait_method_of_the_parent() {
    let program = |vis: &str, call: &str| {
        format!(
            "trait T {{ {vis} function h() -> int {{ return 1; }} }} \
             open class A {{ use T; }} \
             open class Mid extends A {{}} \
             class B extends Mid {{ function go() -> int {{ return {call}; }} }} \
             function main() -> void {{ var x = new B().go(); }}"
        )
    };
    for call in ["parent.h()", "parent(A).h()", "this.h()"] {
        let ok = program("protected", call);
        assert!(errors_of(&ok).is_empty(), "{call}: {:?}", errors_of(&ok));
        let bad = program("private", call);
        assert!(
            has(&bad, "E-METHOD-VISIBILITY"),
            "{call}: {:?}",
            errors_of(&bad)
        );
    }
}

#[test]
fn parent_constructor_call_to_a_private_constructor_is_error() {
    let bad = "open class A { private constructor() {} } \
               class B extends A { constructor() { parent.constructor(); } } \
               function main() -> void { var b = new B(); }";
    let e = errors_of(bad);
    assert!(
        e.iter().any(|d| d.code == Some("E-CTOR-VISIBILITY")),
        "{e:?}"
    );
    let ok = "open class A { protected constructor() {} } \
              class B extends A { constructor() { parent.constructor(); } } \
              function main() -> void { var b = new B(); }";
    assert!(errors_of(ok).is_empty(), "{:?}", errors_of(ok));
}

#[test]
fn external_public_method_call_is_ok() {
    let src = "class C { function shown() -> int { return 1; } } \
               function main() -> void { var c = new C(); var x = c.shown(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn internal_private_method_call_is_ok() {
    let src = "class C { private function helper() -> int { return 1; } \
                         function run() -> int { return this.helper(); } } \
               function main() -> void { var c = new C(); var x = c.run(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn external_struct_destructure_of_private_field_is_error() {
    // `var C { secret } = c` lowers to a field read → PHP `$c->secret` → rejected if private.
    let src = "class C { constructor(private int secret) {} } \
               function main() -> void { var c = new C(7); var C { secret } = c; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn external_struct_destructure_of_public_field_is_ok() {
    let src = "class C { constructor(public int val) {} } \
               function main() -> void { var c = new C(7); var C { val } = c; }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn external_match_struct_pattern_of_private_field_is_error() {
    let src = "class C { constructor(private int secret) {} } \
               function main() -> int { var c = new C(7); return match c { C { secret } => secret, default => 0 }; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn field_initializer_reads_private_sibling_via_this_is_ok() {
    // Field initializers are checked with `cur_class` set (program.rs check_type_body), so reading an
    // earlier private sibling through `this` is in-scope — guards against a visibility false positive.
    let src = "class C { private int a = 5; int b = this.a + 1; \
                         function bOf() -> int { return this.b; } } \
               function main() -> void { var c = new C(); var x = c.bOf(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

// ── protected + inheritance (owner preserved through `extends`) ─────────────────────────────────

#[test]
fn protected_field_read_from_subclass_is_ok() {
    let src = "open class B { constructor(protected int x) {} } \
               class D extends B { function dx() -> int { return this.x; } } \
               function main() -> void { var d = new D(5); var v = d.dx(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn protected_field_read_from_outside_is_error() {
    let src = "class B { constructor(protected int x) {} } \
               function main() -> void { var b = new B(5); var v = b.x; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

// ── static fields (W0-2, P0 spine repair) ──────────────────────────────────────────────────────
// A `private`/`protected` static read/write from outside its scope used to check clean, print on
// interp/VM, and FATAL on the PHP leg (`Cannot access private property A::$s`) — a three-way spine
// break. Static fields now carry visibility like consts + instance fields, gated on both paths.

#[test]
fn external_private_static_read_is_error() {
    let src = "class A { private static int s = 3; } \
               function main() -> void { var x = A.s; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn external_public_static_read_is_ok() {
    let src = "class A { static int s = 3; } \
               function main() -> void { var x = A.s; }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn internal_private_static_read_is_ok() {
    let src = "class A { private static int s = 3; \
                         function get() -> int { return A.s; } } \
               function main() -> void { var a = new A(); var x = a.get(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn external_private_static_write_is_error() {
    let src = "class A { private static mutable int s = 3; } \
               function main() -> void { A.s = 9; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn external_protected_static_read_is_error() {
    let src = "class A { protected static int s = 3; } \
               function main() -> void { var x = A.s; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

#[test]
fn protected_static_read_from_subclass_is_ok() {
    let src = "open class B { protected static int s = 3; } \
               class D extends B { function ds() -> int { return D.s; } } \
               function main() -> void { var d = new D(); var v = d.ds(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn internal_private_static_read_from_static_method_is_ok() {
    // A static method of the owning class must still see its own private static — `cur_class` has to
    // be set inside a `static function` body (it has no `this`, but the enclosing class IS in scope
    // for visibility). Guards against the W0-2 gate over-rejecting in-class static-method access.
    let src = "class A { private static int s = 3; \
                         static function peek() -> int { return A.s; } } \
               function main() -> void { var x = A.peek(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn external_private_static_compound_write_is_error() {
    // `A.s += 1` desugars to `A.s = A.s + 1` — the read leg (`A.s`) AND the write leg both hit the
    // W0-2 gate, so a compound write from outside is rejected too (the P0 is closed for `+=`/`++`,
    // not only plain `=`).
    let src = "class A { private static mutable int s = 3; } \
               function main() -> void { A.s += 1; }";
    assert!(has(src, "E-FIELD-VISIBILITY"), "{:?}", errors_of(src));
}

// ── DEC-241: asymmetric visibility ───────────────────────────────────────────────────────────────

#[test]
fn private_set_field_assignable_only_inside_owner() {
    let ok = "class C { public private(set) mutable int x = 0; constructor() {} \
                  function bump(): void { this.x = this.x + 1; } } \
              function main() -> void { C c = new C(); c.bump(); discard c.x; }";
    assert!(errors_of(ok).is_empty(), "got {:?}", errors_of(ok));
    let bad = "class C { public private(set) mutable int x = 0; constructor() {} } \
               function main() -> void { C c = new C(); c.x = 5; }";
    let e = errors_of(bad);
    assert!(
        e.iter().any(|d| d.code == Some("E-ASSIGN-SET-VISIBILITY")),
        "got {e:?}"
    );
}

#[test]
fn protected_set_allows_subclass_writes_only() {
    let ok = "open class P { public protected(set) mutable int x = 0; constructor() {} } \
              class D extends P { constructor() {} function set(int v): void { this.x = v; } } \
              function main() -> void { D d = new D(); d.set(3); discard d.x; }";
    assert!(errors_of(ok).is_empty(), "got {:?}", errors_of(ok));
    let bad = "open class P { public protected(set) mutable int x = 0; constructor() {} } \
               function main() -> void { P p = new P(); p.x = 5; }";
    let e = errors_of(bad);
    assert!(
        e.iter().any(|d| d.code == Some("E-ASSIGN-SET-VISIBILITY")),
        "got {e:?}"
    );
}

#[test]
fn set_vis_on_promoted_param_and_static_enforced() {
    let bad = "class C { constructor(public private(set) mutable int n) {} } \
               function main() -> void { C c = new C(1); c.n = 2; }";
    let e = errors_of(bad);
    assert!(
        e.iter().any(|d| d.code == Some("E-ASSIGN-SET-VISIBILITY")),
        "got {e:?}"
    );
    let bad2 = "class C { public private(set) static mutable int total = 0; constructor() {} } \
                function main() -> void { C.total = 9; }";
    let e2 = errors_of(bad2);
    assert!(
        e2.iter().any(|d| d.code == Some("E-ASSIGN-SET-VISIBILITY")),
        "got {e2:?}"
    );
}

#[test]
fn with_override_honors_set_visibility() {
    let bad = "class C { public private(set) mutable int x = 0; constructor() {} } \
               function main() -> void { C c = new C(); C d = c with { x = 9 }; discard d; }";
    let e = errors_of(bad);
    assert!(
        e.iter().any(|d| d.code == Some("E-ASSIGN-SET-VISIBILITY")),
        "got {e:?}"
    );
}

#[test]
fn set_vis_declaration_rules() {
    let e = errors_of(
        "class C { public private(set) int x = 0; constructor() {} } function main() -> void {}",
    );
    assert!(
        e.iter().any(|d| d.code == Some("E-SET-VIS-IMMUTABLE")),
        "got {e:?}"
    );
    let e2 = errors_of(
        "class C { private protected(set) mutable int x = 0; constructor() {} } function main() -> void {}",
    );
    assert!(
        e2.iter().any(|d| d.code == Some("E-SET-VIS-WIDER")),
        "got {e2:?}"
    );
}
