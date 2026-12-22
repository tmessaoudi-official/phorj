//! DEC-557 — what `==` / `!=` transpile TO, asserted on the emitted PHP text.
//!
//! `examples/guide/string-equality.phg` proves the legs AGREE; it cannot tell which emission path
//! produced the agreement, and a regression in `emit_eq`'s decision order (or in one arm of
//! `eq_shape.rs`) hides behind a green example until someone writes the one shape that needs it
//! (the enum-with-a-decimal-payload regression did exactly that). Each case below pins one arm and is
//! sabotaged: removing the arm reddens it.
//!
//! The rule under test: two operands whose kind IS `decimal` (or `decimal?`) compare through the exact
//! `__phorj_dec_cmp` helper (DEC-631); a `string`/scalar operand emits `===`; anything else goes through
//! `__phorj_eq`, which is told where the operands hold a decimal (a PHP string, equal by number).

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

/// `__phorj_eq` compares the operands, told that they hold decimals at `places` (the argument after
/// them, empty for none), and `row` is in the table of the fields that hold one.
fn assert_places(sig: &str, expr: &str, places: &str, row: &str) {
    let php = emit(sig, expr);
    let ret = cmp_return(&php);
    let args = ret.strip_prefix("return __phorj_eq(").expect(ret);
    assert!(
        args.ends_with(&format!("{places});")) && (places.is_empty() || args.contains('[')),
        "`{sig}` / `{expr}` must say `{places}`; got: {ret}"
    );
    assert!(php.contains(row), "no row `{row}` for `{sig}`:\n{php}");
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
fn a_string_operand_is_compared_as_it_is_for_a_map_key_comes_back_a_string() {
    let php = emit("string a, string b", "a == b");
    assert!(
        cmp_return(&php).contains("return $a === $b;"),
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
fn a_nullable_class_holding_a_decimal_says_where_it_is() {
    assert_places(
        "Money? a, Money? b",
        "a == b",
        "",
        "'Money' => ['amount' => 1]",
    );
}

#[test]
fn an_enum_with_a_decimal_payload_says_where_it_is() {
    assert_places(
        "Price a, Price b",
        "a == b",
        "",
        "'Price_Exact' => ['amount' => 1]",
    );
}

#[test]
fn a_list_of_decimal_bearing_enums_says_where_it_is() {
    assert_places(
        "List<Price> a, List<Price> b",
        "a == b",
        "",
        "'Price_Exact' => ['amount' => 1]",
    );
}

#[test]
fn an_interface_typed_operand_sees_its_implementers_decimal_field() {
    assert_places("Shape a, Shape b", "a == b", "", "'Sq' => ['side' => 1]");
}

#[test]
fn a_base_typed_operand_sees_its_subclasses_decimal_field() {
    assert_places("Base a, Base b", "a == b", "", "'Sub' => ['v' => 1]");
}

#[test]
fn a_generic_instantiated_at_decimal_says_where_it_is() {
    assert_places(
        "Box<decimal> a, Box<decimal> b",
        "a == b",
        ", ['s' => 1, 'g' => [1]]",
        "'Box' => ['v' => ['p' => 0]]",
    );
}

#[test]
fn a_directly_constructed_variant_is_typed_as_its_enum() {
    assert_places(
        "int x",
        "new Price.Exact(1.50d) == new Price.Exact(1.5d)",
        "",
        "'Price_Exact' => ['amount' => 1]",
    );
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
fn an_inline_tuple_literal_with_a_decimal_says_where_it_is() {
    assert_places("int x", "(1, 1.50d) == (1, 1.5d)", ", ['t' => [0, 1]]", "");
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

/// A list, a map and a tuple of decimals say which positions hold one.
#[test]
fn a_container_of_decimals_says_where_they_are() {
    for (ty, places) in [
        ("List<decimal>", "['e' => 1]"),
        ("Map<string, List<decimal?>>", "['e' => ['e' => 1]]"),
        ("(string, decimal)", "['t' => [0, 1]]"),
        (
            "Map<string, Box<decimal>>",
            "['e' => ['s' => 1, 'g' => [1]]]",
        ),
    ] {
        let sig = format!("{ty} a, {ty} b");
        assert_places(&sig, "a == b", &format!(", {places}"), "");
    }
}

/// A program that compares no decimal gets the helper without them.
#[test]
fn a_program_without_a_decimal_gets_the_plain_helper() {
    let src = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
        class Plain { constructor(public string n) {} }\n\
        #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.printLine(\"{new Plain(\"1\") == new Plain(\"1.0\")}\"); }\n";
    let php = cli::cmd_transpile(src).expect("transpiles");
    assert!(php.contains("function __phorj_eq($a, $b) {"), "{php}");
    assert!(!php.contains("__phorj_dec_cmp"), "{php}");
}

/// Equality of values that hold decimals: exact at every digit, scale-insensitive, and every other
/// value beside them compared as itself. The same answers on every leg.
#[test]
fn values_that_hold_decimals_are_equal_as_they_are_natively() {
    let src = r#"package Main;
import Core.Output; import Core.List; import Core.Map; import Core.Runtime.Entry; import Core.Runtime.EntryKind;
class Money { constructor(public decimal amount, public string code, public int? n) {} }
class Box<T> { constructor(public T v, public List<T> all) {} }
interface Has<T> { function get(): T; }
class Pair<A, B> implements Has<B> { constructor(public A a, public B b) {} function get(): B { return this.b; } }
trait Priced { public decimal price = 1.50d; }
class Item { use Priced; constructor(public string sku) {} }
enum Price { Exact(decimal amount), Label(string text) }
function box(decimal v, decimal w): Box<decimal> { return new Box(v, [w]); }
class Node { public mutable Node? next = null; constructor(public decimal d) {} }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    decimal a = 1.0000000000000000001d; decimal b = 1.0000000000000000002d;
    List<decimal> xs = [a, 2.50d]; List<decimal> ys = [b, 2.5d];
    Output.printLine("list {xs == ys} {xs == [a, 2.5d]} {xs != ys}");
    Output.printLine("search {List.contains(xs, b)} {List.contains(xs, 2.500d)} {List.unique([a, b, 2.5d, 2.50d]).length()}");
    Map<string, decimal> m = ["k" => a]; Map<string, decimal> n = ["k" => b];
    Output.printLine("map {m == n} {m == ["k" => 1.00000000000000000010d]}");
    Output.printLine("tuple {(a, "1") == (b, "1")} {(a, "1") == (a, "1.0")} {(1.0d, "1") == (1d, "1")}");
    Money x = new Money(1.50d, "1", null);
    Output.printLine("class {x == new Money(1.5d, "1", null)} {x == new Money(1.5d, "1.0", null)} {x == new Money(1.5d, "1", 0)} {new Money(a, "", 1) == new Money(b, "", 1)}");
    Output.printLine("generic {box(a, a) == box(b, a)} {box(1.0d, a) == box(1.00d, b)} {box(1.0d, 2.0d) == box(1.00d, 2d)}");
    Has<decimal> p = new Pair("x", 1.50d); Has<decimal> q = new Pair("x", 1.5d);
    Output.printLine("interface {p == q}");
    Output.printLine("trait {new Item("1") == new Item("1")} {new Item("1") == new Item("1.0")}");
    Output.printLine("enum {new Price.Exact(1.50d) == new Price.Exact(1.5d)} {new Price.Exact(a) == new Price.Exact(b)} {new Price.Label("1.50") == new Price.Label("1.5")}");
    Node c = new Node(1.50d); c.next = c; Node d = new Node(1.5d); d.next = d;
    Output.printLine("cycle {c == d}");
}
"#;
    let want =
        "list false true true\nsearch false true 3\nmap false true\ntuple false false true\n\
        class true false false false\ngeneric false false true\ninterface true\ntrait true false\n\
        enum true false false\ncycle true\n";
    assert_eq!(cli::cmd_treewalk(src).expect("tree-walker"), want);
    assert_eq!(cli::cmd_run(src).expect("VM"), want);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let code = cli::cmd_transpile(src).expect("transpiles");
    let args = ["-d", "display_errors=1", "-r"];
    let code = code.trim_start_matches("<?php");
    let out = std::process::Command::new(&php)
        .args(args)
        .arg(code)
        .output();
    let out = out.expect("a php to run");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        want,
        "{out:?}\n{code}"
    );
}
