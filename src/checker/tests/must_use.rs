//! Must-use returns (M-must-use Slice A): a non-`void`/`Empty` result used as a bare statement is
//! `E-UNUSED-VALUE`; `discard <expr>;` is the escape hatch; `void`/`Empty` results may be dropped.
use super::support::*;

#[test]
fn unused_non_void_call_is_error() {
    let errs = errors_of("function f(): int { return 1; } function main(): void { f(); }");
    assert!(
        errs.iter().any(|e| e.code == Some("E-UNUSED-VALUE")),
        "got {errs:?}"
    );
}

#[test]
fn discard_exempts_a_non_void_call() {
    let errs = errors_of("function f(): int { return 1; } function main(): void { discard f(); }");
    assert!(errs.is_empty(), "got {errs:?}");
}

/// Whatever the statement starts with: the hint of `E-UNUSED-VALUE` says to write `discard` before it.
#[test]
fn discard_drops_any_value() {
    for value in [
        "this.f()",
        "match (1) { default => 2 }",
        "function(): int => 1",
        "~1",
        "1 + 2",
        "1.5",
        "1.5d",
        "\"a\"",
        "b\"a\"",
        "true",
        "false && true",
        "null",
        "if (true) { 1 } else { 2 }",
        "!true",
        "!!true",
        "!this.b()",
        "!new A().b()",
        "-this.f()",
        "-(1 + 2)",
    ] {
        let class = |s: &str| {
            format!("class A {{ function f(): int {{ return 1; }} function b(): bool {{ return true; }} function g(): void {{ {s}; }} }} function main(): void {{ new A().g(); }}")
        };
        let errs = errors_of(&class(&format!("discard {value}")));
        assert!(errs.is_empty(), "{value}: {errs:?}");
        // An `if` that starts a statement is one, and its values are bare statements.
        if !value.starts_with("if") {
            assert_eq!(errors_of(&class(value)).len(), 1, "{value}");
        }
    }
    let named =
        "function main(): void { mutable int discard = 3; discard = discard - 1; discard += 1; }";
    assert!(errors_of(named).is_empty());
    let unwrapped =
        "class B { function m(): void {} } function f(B? discard): void { discard!.m(); }";
    let errs = errors_of(unwrapped);
    assert!(errs.is_empty(), "{errs:?}");
}

/// A call and an index of something called `discard` stay what they are, and one of nothing says why.
#[test]
fn a_discard_that_is_none_is_explained() {
    let main =
        |s: &str| format!("function f(): int {{ return 1; }} function main(): void {{ {s}; }}");
    for s in [
        "discard (f())",
        "discard (f()) + 1",
        "discard [f()]",
        "discard !(f() == 1)",
    ] {
        let errs = errors_of(&main(s));
        let e = errs.iter().find(|e| e.message.contains("`discard`"));
        let e = e.unwrap_or_else(|| panic!("{s}: {errs:?}"));
        assert!(
            e.hint
                .as_deref()
                .is_some_and(|h| h.contains("does not begin with")),
            "{s}: {e:?}"
        );
    }
}

#[test]
fn void_call_needs_no_discard() {
    let errs = errors_of("function noop(): void {} function main(): void { noop(); }");
    assert!(errs.is_empty(), "got {errs:?}");
}

#[test]
fn used_result_is_not_flagged() {
    let errs = errors_of(
        "function f(): int { return 1; } function main(): void { int x = f(); discard f(); }",
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-UNUSED-VALUE")),
        "got {errs:?}"
    );
}

#[test]
fn bare_arithmetic_statement_is_unused() {
    let errs = errors_of("function main(): void { 1 + 1; }");
    assert!(
        errs.iter().any(|e| e.code == Some("E-UNUSED-VALUE")),
        "got {errs:?}"
    );
}

#[test]
fn discard_contextual_keyword_not_reserved() {
    // `discard` is contextual: a value-use (here a call to a fn literally named `discard`) is not the
    // discard statement. The gate only treats statement-leading `discard <Ident|new>` as the keyword.
    let errs = errors_of("function discard(): void {} function main(): void { discard(); }");
    assert!(errs.is_empty(), "got {errs:?}");
}
