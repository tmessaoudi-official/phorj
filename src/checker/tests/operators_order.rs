//! What `<`, `>` and `<=>` refuse, by code.

use super::support::*;

fn codes(src: &str) -> Vec<&'static str> {
    errors_of(src).iter().filter_map(|d| d.code).collect()
}

fn refused(expr: &str, code: &str) {
    let src = format!("function main() -> void {{ var x = {expr}; }}");
    let got = codes(&src);
    assert!(got.contains(&code), "{expr}: expected {code}, got {got:?}");
}

#[test]
fn ordering_refuses_what_it_cannot_order() {
    refused("1.5d <=> 2", "E-SPACESHIP-OPERANDS");
    refused("(1, 1.5d) < (1, 2)", "E-ORDER-TUPLE-SHAPE");
    refused("(1, \"a\") < (1, \"b\")", "E-ORDER-OPERANDS");
    refused("\"a\" <=> \"b\"", "E-ORDER-OPERANDS");
    refused("(1, 2) < (1, 2.0)", "E-ORDER-TUPLE-SHAPE");
    refused("(1, 2) >= (1, 2, 3)", "E-ORDER-TUPLE-SHAPE");
    refused("1 <=> 2.0", "E-SPACESHIP-OPERANDS");
    refused("(1, 2) <=> 3", "E-SPACESHIP-OPERANDS");
}

#[test]
fn ordering_accepts_numbers_and_tuples_of_them() {
    for ok in [
        "1 < 2",
        "1.5d < 2",
        "(1, 2.0) < (1, 3.0)",
        "(1, 2) <=> (2, 1)",
        "(1, 1.5d) < (1, 2.5d)",
        "1.5d <=> 2.5d",
    ] {
        let src = format!("function main() -> void {{ var x = {ok}; }}");
        assert!(codes(&src).is_empty(), "{ok}: {:?}", codes(&src));
    }
}
