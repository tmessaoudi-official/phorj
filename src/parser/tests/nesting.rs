//! Every way a tree can grow without the parser running out of stack first is refused at a limit, and
//! the largest input inside the limit parses.

use super::support::*;
use crate::limits::{MAX_ELSE_IF_CHAIN, MAX_EXPR_DEPTH, MAX_NEST_DEPTH};

fn parse(body: &str) -> Result<(), String> {
    let src = format!("package Main;\nfunction main(): void {{ {body} }}");
    // The limits are set for the big stack every verb runs on, not for a test thread's.
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || {
            let r = Parser::new(lex(&src).unwrap()).parse_program();
            r.map(drop).map_err(|e| e.to_string())
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn a_chain_of_links_is_bounded_by_the_expression_limit() {
    for (head, link) in [
        ("discard a", ".a"),
        ("discard a", "?.a"),
        ("discard a", "()"),
        ("discard a", "[0]"),
        ("discard a", "!"),
        ("var q = 1", " + 1"),
        ("var q = 1", " ** 1"),
        ("discard a", " ?? a"),
        ("discard a", " |> f"),
    ] {
        parse(&format!("{head}{};", link.repeat(400))).unwrap_or_else(|e| panic!("{link}: {e}"));
        let e = parse(&format!("{head}{};", link.repeat(MAX_EXPR_DEPTH + 1))).unwrap_err();
        assert!(e.contains("nests too deeply"), "{link}: {e}");
    }
}

#[test]
fn a_recursion_of_the_parser_is_bounded_by_the_nesting_limit() {
    let deep = |open: &str, mid: &str, close: &str| {
        let n = MAX_NEST_DEPTH + 1;
        format!("{}{mid}{}", open.repeat(n), close.repeat(n))
    };
    for body in [
        deep("{", "", "}"),
        deep("if (true) {", "", "}"),
        deep("while (true) {", "", "}"),
        format!("var q = {};", deep("(", "1", ")")),
        format!("var q = {};", deep("[", "1", "]")),
        format!("var q = {};", deep("!", "true", "")),
        format!("var q = {};", deep("- ", "1", "")),
        format!("var q = {};", deep("new A(", "1", ")")),
        format!("var q = {};", deep("function() => ", "1", "")),
        format!(
            "var q = {};",
            deep("function(): void { var z = ", "1", "; }")
        ),
        // An interpolation goes on counting from where it stands.
        format!(
            "var q = {0}\"{{{0}1{1}}}\"{1};",
            "(".repeat(MAX_NEST_DEPTH / 2),
            ")".repeat(MAX_NEST_DEPTH / 2)
        ),
        format!("var q = function({} x) => 1;", deep("List<", "int", ">")),
        format!("var q = function({} f) => 1;", deep("() => ", "int", "")),
        format!("var q = match (x) {{ {} => 1 }};", deep("Some(", "_", ")")),
    ] {
        let e = parse(&body).unwrap_err();
        assert!(e.contains("nests too deeply"), "{}: {e}", &body[..60]);
    }
}

#[test]
fn an_else_if_chain_has_its_own_limit() {
    let chain = |n: usize| format!("if (a) {{ }}{}", " else if (a) { }".repeat(n));
    parse(&chain(MAX_ELSE_IF_CHAIN)).unwrap();
    let e = parse(&chain(MAX_ELSE_IF_CHAIN + 1)).unwrap_err();
    assert!(e.contains("`else if` chain nests too deeply"), "{e}");
    // Chains side by side do not add up.
    parse(&format!("{} {}", chain(1500), chain(1500))).unwrap();
}

/// Siblings are not depth: a long list of small expressions parses.
#[test]
fn a_wide_program_is_not_a_deep_one() {
    let n = MAX_EXPR_DEPTH + 1;
    parse(&format!("var q = [{}];", "1 + 1, ".repeat(n) + "1")).unwrap();
    parse(&"discard a.b;".repeat(n)).unwrap();
}

/// Each alternative of an or-pattern copies the arm's body, so nested ones multiply: the total is
/// bounded, and what a real program writes is far below it.
#[test]
fn nested_or_patterns_are_bounded_by_what_they_copy() {
    let nested = |n: usize| {
        format!(
            "{}1{}",
            "match (x) { 1 | 2 => ".repeat(n),
            ", default => 0 }".repeat(n)
        )
    };
    parse(&format!("var q = {};", nested(6))).unwrap();
    // The copies count through an interpolation and through a lambda too.
    let hole = format!("\"{{{}}}\"", nested(40).replace('}', "\\}"));
    let mut lambda = "1".to_string();
    for _ in 0..40 {
        lambda = format!("match (x) {{ 1 | 2 => function() => {lambda}, default => 0 }}");
    }
    // Neither level alone is large: a wide body in an interpolation, copied by many alternatives.
    let wide = format!(
        "match (x) {{ {} => \"{{{}1}}\", default => \"\" }}",
        vec!["1"; 300].join(" | "),
        "1 + ".repeat(500)
    );
    // One long literal, copied by many alternatives.
    let long = format!(
        "match (x) {{ {} => \"{}\", default => \"\" }}",
        vec!["1"; 300].join(" | "),
        "a".repeat(40_000)
    );
    for body in [nested(40), hole, lambda, wide, long] {
        let e = parse(&format!("var q = {body};")).unwrap_err();
        assert!(e.contains("copy too much code"), "{e}");
    }
}

/// Each way out of a `try` runs its own copy of the `finally` (COMPILE-SIZE).
#[test]
fn nested_finally_blocks_are_bounded_by_what_they_copy() {
    let nested = |n: usize| {
        format!(
            "{}g();{}",
            "try { g(); } finally { ".repeat(n),
            " }".repeat(n)
        )
    };
    let main = |body: &str| {
        let src = format!("package Main;\nfunction main(): void {{ {body} }}");
        Parser::new(lex(&src).unwrap()).parse_program()
    };
    main(&nested(10)).unwrap();
    let exits = format!(
        "try {{ {} }} finally {{ {} }}",
        "if (b) { return; } ".repeat(2_000),
        "g(); ".repeat(200)
    );
    // The ways out of a function inside the `try` are not its own.
    let own = format!(
        "try {{ {} }} finally {{ {} }}",
        "h(function(): void { return; }); ".repeat(2_000),
        "g(); ".repeat(200)
    );
    main(&own).unwrap();
    // Nor is the `?` of a type.
    main(&own.replace("h(function(): void { return; }); ", "int? x = 1; ")).unwrap();
    // Blocks beside each other grow with the file and do not multiply.
    let one = format!(
        "try {{ g(); }} catch (E e) {{ g(); }} finally {{ {} }} ",
        "g(); ".repeat(30)
    );
    main(&one.repeat(6_000)).unwrap();
    let inner = format!("(function(): int {{ {} return 1; }})()", nested(24));
    let hole = format!("h(\"{{{}}}\");", inner.replace('}', "\\}"));
    for body in [nested(24), nested(400), exits, hole] {
        let e = main(&body).unwrap_err();
        assert_eq!(e.code, Some("E-FINALLY-SIZE"), "{e:?}");
    }
    assert!(crate::cli::cmd_explain("E-FINALLY-SIZE").is_ok());
}

#[test]
fn the_or_pattern_limit_has_a_code_and_an_entry() {
    let src = format!(
        "package Main;\nfunction main(): void {{ var q = {}1{}; }}",
        "match (x) { 1 | 2 => ".repeat(40),
        ", default => 0 }".repeat(40)
    );
    let e = Parser::new(lex(&src).unwrap()).parse_program().unwrap_err();
    assert_eq!(e.code, Some("E-OR-PATTERN-SIZE"));
    assert!(crate::cli::cmd_explain("E-OR-PATTERN-SIZE").is_ok());
}
