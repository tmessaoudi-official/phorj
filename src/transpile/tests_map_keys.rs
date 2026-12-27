//! PHP transpiler tests — a `Map<string, V>`'s keys stay strings on the PHP leg (R9-AE-7). PHP
//! stores an integer-like string key (`"1"`, `"-5"`) as an int, so every place that hands a key to
//! user code turns it back into a string when the key kind is known to be `string`.

use super::emit;
use crate::parser::Parser;
use crate::tokenizer::lex;

fn php(src: &str) -> String {
    let tokens = lex(src).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    let prog = crate::checker::file_imports::with_module_paths(prog);
    emit(&prog, &crate::checker::Reified::default()).expect("emit")
}

const HEAD: &str = "import Core.Map; import Core.Output; ";

#[test]
fn string_keys_come_back_as_strings_from_keys_entries_and_the_two_binding_for() {
    let out = php(&format!(
        "{HEAD}function main(): void {{ Map<string, int> m = new Map<string, int>(); \
         for (string k in Map.keys(m)) {{ Output.printLine(k); }} \
         for ((a, b) in Map.entries(m)) {{ Output.printLine(a); }} \
         for (string k, int v in m) {{ Output.printLine(k); }} }}"
    ));
    assert!(
        out.contains("array_map('strval', array_keys($m))"),
        "keys:\n{out}"
    );
    assert!(
        out.contains("array_map(null, array_map('strval', array_keys($m)), array_values($m))"),
        "entries:\n{out}"
    );
    assert!(out.contains("$k = (string) $k;"), "two-binding for:\n{out}");
}

#[test]
fn int_keys_keep_the_bare_form() {
    let out = php(&format!(
        "{HEAD}function main(): void {{ Map<int, int> m = new Map<int, int>(); \
         for (int k in Map.keys(m)) {{ Output.printLine(\"{{k}}\"); }} \
         for (int k, int v in m) {{ Output.printLine(\"{{k}}\"); }} }}"
    ));
    assert!(out.contains("array_keys($m)"), "keys:\n{out}");
    assert!(!out.contains("strval"), "no cast for int keys:\n{out}");
    assert!(!out.contains("(string) $k"), "no cast in the loop:\n{out}");
}

/// Inside a generic function the transpiler alone cannot tell what a key is: without the checker's
/// facts (`Reified::default()`) the native's own text stays. With them the caller says it
/// (`checker::key_witness`, `tests/map_keys_php.rs`).
#[test]
fn an_erased_generic_key_keeps_the_bare_form() {
    let out = php(&format!(
        "{HEAD}function firstKey<K, V>(Map<K, V> m): K {{ return Map.keys(m)[0]; }} \
         function main(): void {{ }}"
    ));
    assert!(out.contains("array_keys($m)"), "keys:\n{out}");
    assert!(!out.contains("strval"), "no fact, no conversion:\n{out}");
}

/// A generic native's map whose key type comes from a lambda: a declared `: string` return binds it,
/// so `List.groupBy(xs, function(string s): string => s).keys()` converts its keys too.
#[test]
fn a_lambda_declared_string_return_binds_the_key_kind() {
    let out = php(&format!(
        "{HEAD}import Core.List; function main(): void {{ \
         for (string k in Map.keys(List.groupBy([\"7\"], function(string s): string => s))) \
         {{ Output.printLine(k); }} }}"
    ));
    assert!(
        out.contains("array_map('strval', array_keys("),
        "keys:\n{out}"
    );
}
