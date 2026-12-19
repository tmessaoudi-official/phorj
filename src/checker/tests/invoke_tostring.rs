//! DEC-331 D9 — `#[Invoke]` / `#[ToString]` checker behaviour: positive resolution + every guard.

use super::support::*;

fn has(errs: &[Diagnostic], code: &str) -> bool {
    errs.iter().any(|d| d.code == Some(code))
}

const ADDER: &str = "class Adder { \
    constructor(public int bias) {} \
    #[Invoke] function add(int x): int { return x + this.bias; } \
    #[Invoke] function addPair(int x, int y): int { return x + y + this.bias; } \
    #[ToString] function describe(): string { return \"A\"; } }";

#[test]
fn invoke_and_tostring_check_clean() {
    let errs = errors_of(&format!(
        "import Core.Output; {ADDER} \
         function main(): void {{ Adder a = new Adder(1); \
           Output.printLine(\"{{a(5)}}\"); Output.printLine(\"{{a(1, 2)}}\"); \
           Output.printLine(\"{{a.add(5)}}\"); Output.printLine(\"{{a}}\"); }}"
    ));
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}

#[test]
fn invoke_result_is_an_arithmetic_operand() {
    // Invariant 7 (CTy-operand): the rewritten method call must type as the operand the checker proved.
    let errs = errors_of(&format!(
        "{ADDER} function main(): void {{ Adder a = new Adder(1); int n = a(5) + 1; }}"
    ));
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}

#[test]
fn invoke_on_free_function_is_attribute_target() {
    let errs = errors_of("#[Invoke] function f(int x): int { return x; }");
    assert!(has(&errs, "E-ATTRIBUTE-TARGET"), "{errs:?}");
}

#[test]
fn tostring_on_static_method_is_attribute_target() {
    let errs = errors_of("class C { #[ToString] static function s(): string { return \"\"; } }");
    assert!(has(&errs, "E-ATTRIBUTE-TARGET"), "{errs:?}");
}

#[test]
fn tostring_wrong_signature_is_rejected() {
    let params = errors_of("class C { #[ToString] function t(int x): string { return \"\"; } }");
    assert!(has(&params, "E-TOSTRING-SIGNATURE"), "params: {params:?}");
    let ret = errors_of("class C { #[ToString] function t(): int { return 0; } }");
    assert!(has(&ret, "E-TOSTRING-SIGNATURE"), "ret: {ret:?}");
}

/// TOSTRING-THROWS-ESCAPES (ruled: a `throws` clause is refused): an interpolation is not checked as a
/// call, so a throwing stringify method let a checked exception escape a function that neither
/// catches nor declares it.
#[test]
fn tostring_with_a_throws_clause_is_rejected() {
    let errs = errors_of(
        "class BadError implements Error { function message(): string { return \"no\"; } } \
         class C { #[ToString] function t(): string throws BadError { throw new BadError(); } }",
    );
    assert!(has(&errs, "E-TOSTRING-SIGNATURE"), "{errs:?}");
    let clean = errors_of("class C { #[ToString] function t(): string { return \"\"; } }");
    assert!(clean.is_empty(), "{clean:?}");
}

#[test]
fn two_tostring_methods_is_duplicate() {
    let errs = errors_of(
        "class C { #[ToString] function a(): string { return \"\"; } \
                   #[ToString] function b(): string { return \"\"; } }",
    );
    assert!(has(&errs, "E-TOSTRING-DUPLICATE"), "{errs:?}");
}

#[test]
fn two_invoke_methods_same_signature_is_duplicate() {
    let errs = errors_of(
        "class C { #[Invoke] function a(int x): int { return x; } \
                   #[Invoke] function b(int y): int { return y; } }",
    );
    assert!(has(&errs, "E-INVOKE-DUPLICATE"), "{errs:?}");
}

#[test]
fn invoke_method_with_default_param_is_rejected() {
    // DEC-331 slice 1: `#[Invoke]` uses exact-arity resolution, so a default/variadic param is
    // rejected (no silent divergence from the direct call). Honoring defaults is slice 1b.
    let errs =
        errors_of("class C { #[Invoke] function m(int x, int y = 0): int { return x + y; } }");
    assert!(has(&errs, "E-INVOKE-DEFAULTS"), "{errs:?}");
}

#[test]
fn object_in_string_context_without_tostring_is_no_tostring() {
    let errs = errors_of(
        "import Core.Output; class C { constructor(public int n) {} } \
         function main(): void { C c = new C(1); Output.printLine(\"{c}\"); }",
    );
    assert!(has(&errs, "E-NO-TOSTRING"), "{errs:?}");
}

#[test]
fn conversion_tostring_without_tostring_is_no_tostring() {
    let errs = errors_of(
        "import Core.Conversion; class C { constructor(public int n) {} } \
         function main(): void { C c = new C(1); string s = Conversion.toString(c); }",
    );
    assert!(has(&errs, "E-NO-TOSTRING"), "{errs:?}");
}

#[test]
fn calling_a_non_invoke_instance_is_not_callable() {
    let errs = errors_of(
        "class C { constructor(public int n) {} } \
         function main(): void { C c = new C(1); int r = c(5); }",
    );
    assert!(has(&errs, "E-NOT-CALLABLE"), "{errs:?}");
}

#[test]
fn invoke_call_with_no_matching_overload_is_no_match() {
    let errs = errors_of(&format!(
        "{ADDER} function main(): void {{ Adder a = new Adder(1); string bad = \"x\"; int r = a(bad); }}"
    ));
    assert!(has(&errs, "E-OVERLOAD-NO-MATCH"), "{errs:?}");
}

#[test]
fn trait_with_two_tostring_methods_is_duplicate() {
    // Fix #2: uniqueness is enforced on traits too (they flatten into using classes).
    let errs = errors_of(
        "trait T { #[ToString] function a(): string { return \"\"; } \
                   #[ToString] function b(): string { return \"\"; } }",
    );
    assert!(has(&errs, "E-TOSTRING-DUPLICATE"), "{errs:?}");
}

#[test]
fn tostring_role_is_inherited() {
    // A subclass with no own `#[ToString]` stringifies through the inherited one (no E-NO-TOSTRING).
    let errs = errors_of(
        "import Core.Output; \
         open class Base { #[ToString] function d(): string { return \"b\"; } } \
         class Sub extends Base {} \
         function main(): void { Sub s = new Sub(); Output.printLine(\"{s}\"); }",
    );
    assert!(
        errs.is_empty(),
        "expected clean (inherited #[ToString]), got {errs:?}"
    );
}

/// CONVERSION-TOSTRING-UNCHECKED: `Conversion.toString` takes what interpolation takes, by every
/// route (qualified call, function import, UFCS). Each of these checked clean and then faulted on
/// the native legs, while PHP printed `Array`, `ab` or an empty line and exited 0.
#[test]
fn conversion_tostring_refuses_what_interpolation_refuses() {
    let classes = "class C { constructor(public int n) {} } \
                   class S { #[ToString] function show(): string { return \"s\"; } }";
    let params = [
        "List<int> x",
        "Map<string, int> x",
        "Set<int> x",
        "int? x",
        "C? x",
        "S? x",
        "C x",
        "int | C x",
        "bytes x",
        "(int) => int x",
    ];
    for param in params {
        for (imp, call) in [
            ("import Core.Conversion;", "Conversion.toString(x)"),
            ("import Core.Conversion.toString;", "toString(x)"),
            ("import Core.Conversion;", "x.toString()"),
        ] {
            let src = format!(
                "{imp} {classes} \
                 function f({param}): string {{ return {call}; }}"
            );
            let errs = errors_of(&src);
            // An optional receiver never reaches UFCS: `x.toString()` on `T?` is `E-OPT-USE`.
            let opt_ufcs = param.contains("? ") && call == "x.toString()";
            let code = if opt_ufcs {
                "E-OPT-USE"
            } else {
                "E-NO-TOSTRING"
            };
            assert!(has(&errs, code), "{param} via {call}: {errs:?}");
        }
    }
    let errs = errors_of(
        "import Core.Conversion; function g<T>(T x): string { return Conversion.toString(x); }",
    );
    assert!(has(&errs, "E-NO-TOSTRING"), "type parameter: {errs:?}");
    // A `#[ToString]` receiver through UFCS: the rewrite cannot reach it, so it is refused with a
    // pointer to the qualified form (it faulted on both native legs).
    let errs = errors_of(&format!(
        "import Core.Conversion; {classes} function f(S x): string {{ return x.toString(); }}"
    ));
    assert!(
        has(&errs, "E-NO-TOSTRING"),
        "ToString receiver via UFCS: {errs:?}"
    );
}

/// The shapes that run alike on every leg stay accepted, by every route that reaches them.
#[test]
fn conversion_tostring_accepts_primitives_unions_of_them_and_tostring_classes() {
    let classes = "class S { #[ToString] function show(): string { return \"s\"; } }";
    for param in [
        "int x",
        "float x",
        "decimal x",
        "bool x",
        "string x",
        "int | string x",
    ] {
        for (imp, call) in [
            ("import Core.Conversion;", "Conversion.toString(x)"),
            ("import Core.Conversion.toString;", "toString(x)"),
            ("import Core.Conversion;", "x.toString()"),
        ] {
            let errs = errors_of(&format!(
                "{imp} {classes} function f({param}): string {{ return {call}; }}"
            ));
            assert!(
                errs.is_empty(),
                "{param} via {call}: expected clean, got {errs:?}"
            );
        }
    }
    for (imp, call) in [
        ("import Core.Conversion;", "Conversion.toString(x)"),
        ("import Core.Conversion.toString;", "toString(x)"),
    ] {
        let errs = errors_of(&format!(
            "{imp} {classes} function f(S x): string {{ return {call}; }}"
        ));
        assert!(
            errs.is_empty(),
            "S via {call}: expected clean, got {errs:?}"
        );
    }
}

/// `u as string` on a union lowers to the same native, so the same rule holds there.
#[test]
fn union_as_string_needs_every_member_primitive() {
    let errs = errors_of(
        "class C { constructor(public int n) {} } \
         function f(int | C x): string { return x as string; }",
    );
    assert!(has(&errs, "E-CAST-TYPE"), "{errs:?}");
    let errs = errors_of("function f(int | string x): string { return x as string; }");
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}
