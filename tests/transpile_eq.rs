//! DEC-557 — what `==` / `!=` transpile TO, asserted on the emitted PHP text.
//!
//! `examples/guide/string-equality.phg` proves the legs AGREE; it cannot tell which emission path
//! produced the agreement, and a regression in `emit_eq`'s decision order (or in one arm of
//! `kind_has_decimal`) hides behind a green example until someone writes the one shape that needs it
//! (the enum-with-a-decimal-payload regression did exactly that). Each case below pins one arm and is
//! sabotaged: removing the arm reddens it.
//!
//! The rule under test: two operands whose kind IS `decimal` (or `decimal?`) compare through the exact
//! `__phorj_dec_cmp` helper (DEC-631); any other kind that CONTAINS a decimal keeps PHP's loose `==` (a decimal is a PHP string
//! carrier and Phorj's decimal equality is numeric); a `string`/scalar operand emits `===`; anything the
//! transpiler cannot pin goes through `__phorj_eq`.

use phorj::cli;

const DECLS: &str = r#"
enum Price { Exact(decimal amount), Label(string text) }
interface Shape { function area(): decimal; }
class Sq implements Shape {
    constructor(public decimal side) {}
    function area(): decimal { return this.side; }
}
open class Base { constructor() {} }
class Sub extends Base { constructor(public decimal v) {} }
class Money { constructor(public decimal amount) {} }
class Plain { constructor(public int n) {} }
class Named { constructor(public string? s) {} }
class Box<T> { constructor(public T v) {} }
class Tagged<T> { constructor(public T v, public Set<string> s) {} }
function mk(): decimal { return 1.50d; }
function idt<T>(T x): T { return x; }
"#;

/// Transpile `function cmp(<sig>): bool { return <expr>; }` next to the shared declarations.
fn emit(sig: &str, expr: &str) -> String {
    let src = format!(
        "package Main;\nimport Core.Output;\nimport Core.List;\nimport Core.Map;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n{DECLS}\n\
         function cmp({sig}): bool {{ return {expr}; }}\n\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{ Output.printLine(\"x\"); }}\n"
    );
    cli::cmd_transpile(&src).unwrap_or_else(|e| panic!("transpile failed: {e:?}\n{src}"))
}

/// The `return …;` line of the emitted `cmp` function.
fn cmp_return(php: &str) -> &str {
    let start = php.find("function cmp(").expect("cmp emitted");
    let rest = &php[start..];
    let line = rest
        .lines()
        .find(|l| l.contains("return "))
        .expect("a return line");
    line.trim()
}

fn assert_loose(sig: &str, expr: &str) {
    let php = emit(sig, expr);
    let ret = cmp_return(&php);
    assert!(
        ret.contains(" == ") && !ret.contains("===") && !ret.contains("__phorj_eq"),
        "`{sig}` / `{expr}` must keep LOOSE == (a decimal is inside); got: {ret}"
    );
}

/// Two decimals (DEC-631) compare through the exact `bccomp` helper, never a PHP float compare.
fn assert_dec_cmp(sig: &str, expr: &str, sym: &str) {
    let php = emit(sig, expr);
    let ret = cmp_return(&php);
    assert!(
        ret.contains("__phorj_dec_cmp(") && ret.contains(&format!(") {sym} 0)")),
        "`{sig}` / `{expr}` must compare through __phorj_dec_cmp with `{sym}`; got: {ret}"
    );
    assert!(
        php.contains("function __phorj_dec_cmp("),
        "the helper is not defined:\n{php}"
    );
}

#[test]
fn string_operands_emit_strict_equality() {
    let php = emit("string a, string b", "a == b");
    let ret = cmp_return(&php);
    assert!(
        ret.contains("===") && !ret.contains("__phorj_eq"),
        "got: {ret}"
    );
    let php = emit("string a, string b", "a != b");
    assert!(
        cmp_return(&php).contains("!=="),
        "got: {}",
        cmp_return(&php)
    );
}

#[test]
fn scalar_operands_emit_strict_equality() {
    let ret = emit("int a, int b", "a == b");
    assert!(
        cmp_return(&ret).contains("==="),
        "got: {}",
        cmp_return(&ret)
    );
}

#[test]
fn a_string_operand_is_cast_so_a_php_coerced_map_key_still_equals_its_string() {
    let php = emit("string a, string b", "a == b");
    assert!(
        cmp_return(&php).contains("(string)$a === (string)$b"),
        "got: {}",
        cmp_return(&php)
    );
}

#[test]
fn an_unresolvable_operand_goes_through_the_structural_helper() {
    let src = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
               function cmp<T>(T a, T b): bool { return a == b; }\n\
               #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.printLine(\"x\"); }\n";
    let php = cli::cmd_transpile(src).expect("transpile");
    assert!(
        php.contains("return __phorj_eq($a, $b);"),
        "erased generic must use the helper:\n{php}"
    );
    assert!(
        php.contains("function __phorj_eq("),
        "helper must be emitted once:\n{php}"
    );
}

#[test]
fn a_plain_class_without_a_decimal_uses_the_helper() {
    let php = emit("Plain a, Plain b", "a == b");
    assert!(
        cmp_return(&php).contains("__phorj_eq("),
        "got: {}",
        cmp_return(&php)
    );
}

#[test]
fn decimal_compares_exactly() {
    assert_dec_cmp("decimal a, decimal b", "a == b", "===");
}

#[test]
fn an_optional_decimal_compares_exactly() {
    assert_dec_cmp("decimal? a, decimal? b", "a == b", "===");
}

#[test]
fn a_nullable_class_holding_a_decimal_keeps_loose_equality() {
    assert_loose("Money? a, Money? b", "a == b");
}

#[test]
fn an_enum_with_a_decimal_payload_keeps_loose_equality() {
    assert_loose("Price a, Price b", "a == b");
}

#[test]
fn a_list_of_decimal_bearing_enums_keeps_loose_equality() {
    assert_loose("List<Price> a, List<Price> b", "a == b");
}

#[test]
fn an_interface_typed_operand_sees_its_implementers_decimal_field() {
    assert_loose("Shape a, Shape b", "a == b");
}

#[test]
fn a_base_typed_operand_sees_its_subclasses_decimal_field() {
    assert_loose("Base a, Base b", "a == b");
}

#[test]
fn a_generic_instantiated_at_decimal_keeps_loose_equality() {
    assert_loose("Box<decimal> a, Box<decimal> b", "a == b");
}

#[test]
fn a_directly_constructed_variant_is_typed_as_its_enum() {
    assert_loose("int x", "new Price.Exact(1.50d) == new Price.Exact(1.5d)");
}

#[test]
fn a_coalesce_over_an_optional_decimal_compares_exactly() {
    assert_dec_cmp(
        "decimal? a, decimal? b",
        "(a ?? 0.0d) == (b ?? 0.0d)",
        "===",
    );
}

#[test]
fn a_field_read_off_a_generic_instantiation_compares_exactly() {
    assert_dec_cmp("Box<decimal> a, Box<decimal> b", "a.v == b.v", "===");
}

#[test]
fn a_generic_call_echoes_its_argument_kind() {
    assert_dec_cmp("int x", "idt(mk()) == idt(mk())", "===");
}

#[test]
fn a_native_call_binds_its_type_parameters_from_the_arguments() {
    assert_dec_cmp(
        "Map<string, decimal> a, Map<string, decimal> b",
        "Map.get(a, \"k\") == Map.get(b, \"k\")",
        "===",
    );
    assert_dec_cmp(
        "List<decimal> a, List<decimal> b",
        "(List.first(a) ?? 0.0d) == (List.first(b) ?? 0.0d)",
        "===",
    );
}

#[test]
fn the_helper_keeps_visited_pairs_until_the_outermost_call_returns() {
    // A shared-instance DAG is exponential if a pair is forgotten when its subtree returns.
    let php = emit("Plain a, Plain b", "a == b");
    assert!(
        php.contains("static $depth = 0;") && php.contains("if (--$depth === 0) { $seen = []; }"),
        "the visited-pair set must start at depth 0 and be cleared by the outermost call"
    );
    assert!(
        !php.contains("unset($seen"),
        "a visited pair must not be forgotten per subtree"
    );
}

#[test]
fn an_inline_tuple_literal_with_a_decimal_keeps_loose_equality() {
    assert_loose("int x", "(1, 1.50d) == (1, 1.5d)");
}

#[test]
fn a_non_erased_member_of_a_decimal_instantiation_stays_strict() {
    // `s` is a Set, not the erased `T`: it must NOT borrow the instantiation's `decimal` argument.
    let php = emit("Tagged<decimal> a, Tagged<decimal> b", "a.s == b.s");
    let ret = cmp_return(&php);
    assert!(
        ret.contains("__phorj_eq"),
        "a Set member must use the structural helper: {ret}"
    );
}

/// Audit F1 (2026-10-06): `a ?? b` is `T?` whenever `b` may itself be null — a second optional, a `null`
/// literal, an unresolved operand (`o?.s`), or a chain ending in one. Typed as `a`'s peeled `string`,
/// `==` took the strict path and its `(string)` cast turned a runtime `null` into `""` on the PHP leg.
#[test]
fn a_coalesce_whose_default_may_be_null_goes_through_the_helper() {
    for (sig, expr) in [
        ("string? a, string? b, string? c", "(a ?? b) == c"),
        ("string? a, string? b, string? c", "(a ?? b) != c"),
        ("string? a, string? c", "(a ?? null) == c"),
        ("string? a, Named? o, string? c", "(a ?? o?.s) == c"),
        (
            "string? a, string? b, string? c, string? d",
            "(a ?? b ?? c) == d",
        ),
    ] {
        let php = emit(sig, expr);
        let ret = cmp_return(&php);
        assert!(
            ret.contains("__phorj_eq(") && !ret.contains("(string)"),
            "`{expr}` may be null, so it must use the helper (a cast would turn null into \"\"): {ret}"
        );
    }
}

/// The control: a default that can never be null keeps the strict, cast path.
#[test]
fn a_coalesce_with_a_non_null_default_stays_strict() {
    let php = emit("string? a, string c", "(a ?? \"x\") == c");
    let ret = cmp_return(&php);
    assert!(
        ret.contains("===") && !ret.contains("__phorj_eq"),
        "got: {ret}"
    );
}

/// An arithmetic operand is never optional (the checker refuses one), so a `??` over an unresolved
/// default still routes `+` through the checked helper and a decimal through its own helper.
#[test]
fn a_coalesce_over_an_unresolved_default_keeps_its_arithmetic_helpers() {
    let php = emit(
        "int? x, bool c",
        "((x ?? (match (c) { true => 1, default => 2 })) + 1) == 3",
    );
    let ret = cmp_return(&php);
    assert!(ret.contains("__phorj_checked_add("), "got: {ret}");
    let php = emit(
        "decimal? d, bool c",
        "((d ?? (match (c) { true => 1.50d, default => 2.5d })) * 2) == 3.00d",
    );
    let ret = cmp_return(&php);
    assert!(ret.contains("__phorj_dec_mul("), "got: {ret}");
}

#[test]
fn decimal_inequality_and_ordering_compare_exactly() {
    assert_dec_cmp("decimal a, decimal b", "a != b", "!==");
    assert_dec_cmp("decimal a, decimal b", "a < b", "<");
    assert_dec_cmp("decimal a, decimal b", "a <= b", "<=");
    assert_dec_cmp("decimal a, decimal b", "a > b", ">");
    assert_dec_cmp("decimal a, decimal b", "a >= b", ">=");
    assert_dec_cmp("decimal a, int b", "a > b", ">");
}
