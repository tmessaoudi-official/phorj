//! Checker tests — expression field initializers (Feature B).

use super::support::*;

fn has(src: &str, code: &str) -> bool {
    errors_of(src).iter().any(|e| e.code == Some(code))
}

#[test]
fn computed_default_with_call_is_ok() {
    let src = "function f() -> int { return 9; } \
               class C { int x = f() + 1; constructor() {} } \
               function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn reads_this_and_earlier_sibling_is_ok() {
    let src = "class C { int a = 10; int b = this.a * 2; constructor() {} } \
               function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn no_constructor_class_with_field_init_is_ok() {
    let src = "class C { int x = 5; } function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn reads_later_sibling_is_forward_ref() {
    let src = "class C { int a = this.b; int b = 1; } function main() -> void {}";
    assert!(has(src, "E-FIELD-INIT-FORWARD-REF"));
}

#[test]
fn forward_ref_inside_new_named_arg_or_tuple_is_caught() {
    // Audit A2: the forward-ref walk skipped these three forms, so each read `this.later` before it
    // was initialized at runtime instead of failing the check.
    for src in [
        "class Box { constructor(public int v) {} } \
         class C { Box b = new Box(this.later); int later = 7; } function main(): void {}",
        "function f(int n): int { return n; } \
         class C { int a = f(n: this.later); int later = 7; } function main(): void {}",
        "class C { (int, int) t = (this.later, 1); int later = 7; } function main(): void {}",
    ] {
        assert!(
            has(src, "E-FIELD-INIT-FORWARD-REF"),
            "{src}\n{:?}",
            errors_of(src)
        );
    }
}

#[test]
fn a_match_binder_named_like_a_later_field_is_not_a_forward_ref() {
    // Panel 2026-10-08: the walk read an arm binder `n` in the guard or the body as the later field
    // `n`, and a valid program was rejected. Since round 4 the walk checks only `this.x`: a bare name
    // is never a field read, so a binder cannot collide with one.
    let src = "enum S { Code(int n), Off } \
               class C { int a = match new S.Code(3) { Code(n) when n > 0 => n, default => 0 }; \
               int n = 7; } function main(): void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
    // A later arm that binds nothing reads the bare name, which is never a field: `E-BARE-FIELD`.
    let src = "enum S { Code(int n), Off } \
               class C { int a = match new S.Code(3) { Code(n) => n, default => n }; \
               int n = 7; } function main(): void {}";
    assert!(has(src, "E-BARE-FIELD"), "{:?}", errors_of(src));
    // Round 2: `this.n` is always the field, in the body and in the guard of a binding arm alike —
    // the round-1 binder shadow hid it and the read faulted at runtime.
    for arm in ["Code(n) => this.n + n", "Code(n) when this.n > 0 => n"] {
        let src = format!(
            "enum S {{ Code(int n), Off }} \
             class C {{ int a = match new S.Code(3) {{ {arm}, default => 0 }}; int n = 7; }} \
             function main(): void {{}}"
        );
        assert!(
            has(&src, "E-FIELD-INIT-FORWARD-REF"),
            "{arm}: {:?}",
            errors_of(&src)
        );
    }
}

#[test]
fn a_function_named_like_a_later_field_is_not_a_forward_ref() {
    // Panel 2026-10-08, round 4: a bare name never reads a field (that is `E-BARE-FIELD`), but the
    // walk treated a CALLEE name as one, so a global `k()` beside a later field `k` was rejected — and
    // A2's new arms carried that into `new`, named arguments and tuples.
    for init in [
        "int a = new Box(k()).v;",
        "int a = pick(x: k(), y: 1);",
        "(int, int) a = (k(), 2);",
        "int a = pick(k(), 1);",
    ] {
        let src = format!(
            "class Box {{ constructor(public int v) {{}} }} \
             function k(): int {{ return 5; }} function pick(int x, int y): int {{ return x; }} \
             class C {{ {init} int k = 9; }} function main(): void {{}}"
        );
        assert!(errors_of(&src).is_empty(), "{init}: {:?}", errors_of(&src));
    }
}

#[test]
fn a_bare_value_naming_a_field_and_a_function_is_the_field() {
    // Panel 2026-10-08, round 5: the checker resolved a bare value name as a FUNCTION before a
    // field, while both backends (and the interpreter, the oracle) take the field when there is an
    // instance. So `apply(k)` beside a field `k` and a function `k` type-checked and the legs split
    // three ways. In an instance context it is the field, hence `E-BARE-FIELD`.
    let decls = "function k(): int { return 5; } function apply(() => int f): int { return f(); }";
    for body in [
        "int a = apply(k); int k = 9;",
        "int k = 9; int a = apply(k);",
        "int k = 9; function m(): int { return apply(k); }",
    ] {
        let src = format!("{decls} class C {{ {body} }} function main(): void {{}}");
        assert!(has(&src, "E-BARE-FIELD"), "{body}: {:?}", errors_of(&src));
    }
    // A static method and a static field initializer have no instance, so every leg takes the
    // function there (re-check after round 5: the static initializer printed 5 on all three legs
    // before the fix, and the first version of the fix rejected it).
    for member in [
        "static function s(): int { return apply(k); }",
        "static int s = apply(k);",
    ] {
        let src = format!("{decls} class C {{ int k = 9; {member} }} function main(): void {{}}");
        assert!(
            errors_of(&src).is_empty(),
            "{member}: {:?}",
            errors_of(&src)
        );
    }
    // With no function of that name, a static initializer reading the field is still an error.
    let src = "class C { int k = 9; static int s = k; } function main(): void {}";
    assert!(has(src, "E-BARE-FIELD"), "{:?}", errors_of(src));
}

#[test]
fn self_reference_is_forward_ref() {
    let src = "class C { int a = this.a + 1; } function main() -> void {}";
    assert!(has(src, "E-FIELD-INIT-FORWARD-REF"));
}

#[test]
fn reads_promoted_param_is_ok() {
    // A promoted ctor param is set before field inits, so reading it is allowed.
    let src = "class C { int doubled = this.n * 2; constructor(public int n) {} } \
               function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn init_type_mismatch_is_error() {
    let src = "class C { int x = \"nope\"; constructor() {} } function main() -> void {}";
    assert!(has(src, "E-FIELD-INIT-TYPE"));
}

#[test]
fn closure_default_calling_parent_is_still_rejected() {
    // PARENT-IN-LAMBDA made a `parent` call count as using `this`, so a field-default closure that calls
    // `parent.m()` now also meets E-LAMBDA-THIS; the `parent`-specific error must still be reported.
    let src = "open class A { open function m() -> int { return 7; } } \
               class C extends A { () -> int f = function(): int { return parent.m(); }; } \
               function main() -> void {}";
    assert!(has(src, "E-PARENT-OUTSIDE-METHOD"));
    assert!(has(src, "E-LAMBDA-THIS"));
}

#[test]
fn closure_default_capturing_this_is_lambda_this_error() {
    // A field-default closure that touches `this` is rejected by the existing E-LAMBDA-THIS guard
    // (this-capture defers to the closures slice).
    let src = "class C { int n = 1; (int) -> int f = function(int x) => this.n + x; } \
               function main() -> void {}";
    assert!(has(src, "E-LAMBDA-THIS"));
}

#[test]
fn non_capturing_closure_default_is_ok() {
    let src = "class C { (int) -> int dbl = function(int x) => x * 2; constructor() {} } \
               function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

// --- Feature B-static: runtime static-field initializers ---

#[test]
fn static_computed_initializer_is_ok() {
    let src = "function seed() -> int { return 42; } \
               class C { static int answer = seed(); } \
               function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn static_reading_earlier_static_is_ok() {
    let src = "class C { static int a = 10; static int b = C.a + 1; } \
               function main() -> void {}";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn static_without_initializer_is_error() {
    assert!(errors_of("class C { static int x; }")
        .iter()
        .any(|e| e.code == Some("E-STATIC-NO-INIT")));
}

#[test]
fn static_initializer_type_mismatch_is_error() {
    let src = "function seed() -> string { return \"x\"; } \
               class C { static int answer = seed(); } function main() -> void {}";
    assert!(errors_of(src)
        .iter()
        .any(|e| e.code == Some("E-STATIC-INIT-TYPE")));
}

// ── definite assignment of instance fields (Soundness Batch D) ───────────────────────────────────

#[test]
fn non_optional_field_never_assigned_is_error() {
    // A non-optional field with no initializer and no ctor assignment is a latent runtime fault
    // ("no field x") — the `T` promise is unbacked. Reject it up front.
    let src =
        "class C { mutable int x; constructor() {} } function main() -> void { var c = new C(); }";
    assert!(has(src, "E-FIELD-UNINITIALIZED"), "{:?}", errors_of(src));
}

#[test]
fn non_optional_field_no_ctor_is_error() {
    let src = "class C { int x; } function main() -> void { }";
    assert!(has(src, "E-FIELD-UNINITIALIZED"), "{:?}", errors_of(src));
}

#[test]
fn non_optional_field_assigned_in_ctor_is_ok() {
    let src = "class C { mutable int x; constructor(int v) { this.x = v; } } \
               function main() -> void { var c = new C(5); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn non_optional_field_with_initializer_is_ok() {
    let src =
        "class C { int x = 0; constructor() {} } function main() -> void { var c = new C(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn promoted_non_optional_field_is_ok() {
    let src =
        "class C { constructor(public int x) {} } function main() -> void { var c = new C(5); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn conditionally_assigned_field_is_error() {
    // Assigned only in one branch — not on all paths (finding #4 GAP-2).
    let src = "class C { mutable int x; constructor(bool flag) { if (flag) { this.x = 7; } } } \
               function main() -> void { var c = new C(true); }";
    assert!(has(src, "E-FIELD-UNINITIALIZED"), "{:?}", errors_of(src));
}

#[test]
fn field_assigned_in_both_if_branches_is_ok() {
    let src = "class C { mutable int x; constructor(bool flag) { if (flag) { this.x = 1; } else { this.x = 2; } } } \
               function main() -> void { var c = new C(true); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn optional_field_without_initializer_is_ok() {
    // An optional field defaults to null — no assignment required (DEFAULT-NULL policy).
    let src = "class C { int? n; constructor() {} } function main() -> void { var c = new C(); }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn a_trait_static_initializer_is_type_checked() {
    // Plan row 4c item 1: the pass walked classes only, so a mistyped trait static passed `phg check`
    // and failed at run time on every user's copy.
    let src = "function seed() -> string { return \"x\"; } \
               trait T { static int answer = seed(); } class C { use T; } function main() -> void {}";
    assert!(
        errors_of(src)
            .iter()
            .any(|e| e.code == Some("E-STATIC-INIT-TYPE")),
        "{:?}",
        errors_of(src)
    );
}
