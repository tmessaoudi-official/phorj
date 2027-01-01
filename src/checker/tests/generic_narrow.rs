//! Checker tests: GENERIC-NARROW-ERASED-ARGS-UNCHECKED. A type test carries no type arguments at
//! run time, so narrowing to a generic class (`Box b =>`, `x as Box`, `x instanceof Box`) takes
//! them from the value's static type. Before, they were erased to the poison type, which every
//! check accepts: `b.v + 1` on a `Box<string>` checked clean, the VM refused the program, the
//! tree-walker faulted and PHP printed `8`. Arguments no static type names are unknown (DEC-667 (a)): a use needing the type is refused.

use super::support::*;

const DECLS: &str = "class Box<T> { constructor(public T v) {} } \
                     class Other { constructor(public int n) {} } \
                     interface Shape {} \
                     open class Bag<T> implements Shape { constructor(public T v) {} }";

fn errs(body: &str) -> Vec<String> {
    errors_of(&format!("{DECLS} {body}"))
        .into_iter()
        .map(|d| d.message)
        .collect()
}

/// The narrowing forms, each reading `v` as an `int` operand.
fn forms(scrut: &str) -> [String; 4] {
    [
        format!("function f({scrut} x) -> int {{ return match (x) {{ Box {{ v }} => v + 1, default => 0, }}; }}"),
        format!("function f({scrut} x) -> int {{ return match (x) {{ Box b => b.v + 1, default => 0, }}; }}"),
        format!("function f({scrut} x) -> int {{ if (x instanceof Box) {{ int r = x.v * 2; return r; }} return 0; }}"),
        format!("function f({scrut} x) -> int {{ var b = x as Box; int r = b!.v + 1; return r; }}"),
    ]
}

#[test]
fn a_narrowed_generic_member_keeps_the_arguments_its_static_type_names() {
    // `instanceof` and `as` refuse an optional operand, so `Box<…>?` is tested through `match`.
    let opt = |t: &str| {
        format!("function f(Box<{t}>? x) -> int {{ return match (x) {{ Box b => b.v + 1, default => 0, }}; }}")
    };
    for scrut in ["Box<string> | Other", "Box<string> | int"] {
        for body in forms(scrut).into_iter().chain([opt("string")]) {
            let e = errs(&body);
            assert!(
                e.iter().any(|m| m.contains("string")),
                "`v` is a string here, so `{body}` must be refused, got {e:?}"
            );
        }
    }
    for scrut in ["Box<int> | Other", "Box<int> | int"] {
        for body in forms(scrut).into_iter().chain([opt("int")]) {
            let e = errs(&body);
            assert!(e.is_empty(), "`{body}` must check clean, got {e:?}");
        }
    }
}

/// DEC-667 (a): a narrowing that cannot recover the arguments types the generic members as unknown.
/// A use that needs the type is refused (arithmetic, a typed binding, a typed argument, a member of it).
fn refused_unknown(e: &[String]) -> bool {
    e.iter().any(|m| m.contains("unknown"))
}

/// An order is such a use, and so is a map's key: PHP would order a decimal as the text it holds, and keep
/// `"8"` as `8`.
#[test]
fn an_unknown_value_has_no_order_and_is_no_key() {
    for (use_, code) in [
        ("discard x.xs.sort();", "E-NOT-ORDERED"),
        ("discard x.xs.max();", "E-NOT-ORDERED"),
        ("discard low(x.xs);", "E-BOUND-NOT-SATISFIED"),
        ("discard keyed(x.xs);", "E-BOUND-NOT-SATISFIED"),
    ] {
        let src = format!(
            "package Main; import Core.List; import Core.Bound.Ordered; import Core.Bound.Key; interface Tag {{}}
             class Box<T> implements Tag {{ constructor(public List<T> xs) {{}} }}
             function low<T: Ordered>(List<T> xs): bool {{ return xs[0] < xs[1]; }}
             function keyed<T: Key>(List<T> xs): int {{ Map<T, int> m = [xs[0] => 1]; return m[xs[0]]; }}
             function f(Tag x): void {{ if (x is Box) {{ {use_} }} }}"
        );
        // The whole front end: the bounds are imported.
        let program = crate::cli::parse_program(&src).expect("parses");
        let all = crate::cli::front_end_diagnostics(&program);
        let e: Vec<_> = all.iter().map(|d| (d.code, &d.message)).collect();
        assert_eq!(e.len(), 1, "`{use_}`: got {e:?}");
        assert_eq!(e[0].0, Some(code), "`{use_}`: got {e:?}");
        assert!(e[0].1.contains("`unknown`"), "`{use_}`: got {e:?}");
    }
}

/// A generic interface too: its own `T` was left in what its methods give, and a `T` of the code around took it.
#[test]
fn a_narrowed_generic_interface_says_nothing_of_its_arguments() {
    let decls = "interface Tag {} interface Getter<T> { function get(): T; }
                 class D implements Tag, Getter<decimal> { function get(): decimal { return 1.5d; } }
                 class N implements Getter<int> { function get(): int { return 1; } }
                 class Box<T> implements Tag { constructor(public T v) {} }";
    for body in [
        "function f<T>(Tag a, T x): T { if (a is Getter) { return a.get(); } return x; }",
        "function f<T>(Tag a, T x): T { return match (a) { Getter g => g.get(), default => x }; }",
        "function f<T>(Tag a, T x): T { var g = a as Getter; return g!.get(); }",
        "function f<T>(Tag a, T x): T { return match (a) { Box { v } => v, default => x }; }",
        "function f(Tag a): int { if (a is Getter) { return a.get() + 1; } return 0; }",
    ] {
        let found = errors_of(&format!("{decls} {body}"));
        let e: Vec<String> = found.into_iter().map(|d| d.message).collect();
        assert!(refused_unknown(&e), "`{body}`: got {e:?}");
    }
    for body in [
        "function f(N a): int { if (a is Getter) { return a.get() + 1; } return 0; }",
        "function f(Getter<int> | D a): int { return match (a) { D d => 0, Getter g => 1 }; }",
        "function f(N | int a): int { return match (a) { Getter g => g.get() + 1, default => 0 }; }",
        "function f(Tag a): bool { if (a is Getter) { return a.get() == a.get(); } return false; }",
    ] {
        let found = errors_of(&format!("{decls} {body}"));
        let e: Vec<String> = found.into_iter().map(|d| d.message).collect();
        assert!(e.is_empty(), "`{body}`: got {e:?}");
    }
}

#[test]
fn a_member_that_can_hold_another_instance_is_unknown() {
    // Each scrutinee can hold a `Box` whose `T` is not `string`: through a second `Box` member, or
    // through a subclass of `Box` that implements the other member. `v` must not read as `string`.
    let open = "open class Box<T> { constructor(public T v) {} } interface Tag {} \
                class Both extends Box implements Tag {}";
    for (decls, scrut) in [
        (DECLS, "Box<string> | Box<int>"),
        (open, "Box<string> | Tag"),
    ] {
        for use_ in ["int r = x.v * 2;", "string s = x.v;"] {
            let src = format!(
                "{decls} function f({scrut} x) -> int {{ if (x instanceof Box) {{ {use_} }} return 0; }}"
            );
            let e: Vec<String> = errors_of(&src).into_iter().map(|d| d.message).collect();
            assert!(refused_unknown(&e), "`{scrut}`, `{use_}`: got {e:?}");
        }
    }
}

#[test]
fn an_unknown_member_needing_its_type_is_refused() {
    for body in forms("Shape") {
        let body = body.replace("Box", "Bag");
        let e = errs(&body);
        assert!(refused_unknown(&e), "`{body}`: got {e:?}");
    }
    for use_ in [
        "int n = s.v;",
        "takesInt(s.v);",
        "var w = s.v; int n = w + 1;",
    ] {
        let e = errs(&format!(
            "function takesInt(int n): void {{}} function f(Shape s): void {{ if (s instanceof Bag) {{ {use_} }} }}"
        ));
        assert!(refused_unknown(&e), "`{use_}`: got {e:?}");
    }
}

/// The ruling allows printing too, but the legs disagree on it (a list: native faults, PHP prints
/// `Array`; a `#[ToString]` object: native faults, PHP prints its text), so interpolation stays
/// refused, PENDING DEC-773. Comparing two unknown values and binding one with `var` are allowed;
/// comparing one with a value of a known type is the cross-type refusal.
#[test]
fn an_unknown_member_may_be_compared_and_bound_but_not_yet_printed() {
    let e = errs("function f(Shape s): void { if (s instanceof Bag) { string t = \"v={s.v}\"; } }");
    assert!(
        e.iter()
            .any(|m| m.contains("`unknown` cannot be interpolated")),
        "got {e:?}"
    );
    for use_ in [
        "bool same = s.v == s.v;",
        "var w = s.v; bool same = w == s.v;",
    ] {
        let e = errs(&format!(
            "function f(Shape s): void {{ if (s instanceof Bag) {{ {use_} }} }}"
        ));
        assert!(e.is_empty(), "`{use_}`: got {e:?}");
    }
}

#[test]
fn an_intersection_naming_the_class_fixes_its_arguments() {
    let body = |t: &str| {
        format!(
            "interface Tag {{}} function f(Bag<{t}> & Tag x) -> int {{ if (x instanceof Bag) {{ int r = x.v * 2; return r; }} return 0; }}"
        )
    };
    let e = errs(&body("string"));
    assert!(e.iter().any(|m| m.contains("string")), "got {e:?}");
    let e = errs(&body("int"));
    assert!(e.is_empty(), "got {e:?}");
    // An intersection that does not name `Bag` leaves its arguments unknown.
    let e = errs(
        "interface Tag {} function f(Shape & Tag x) -> int { if (x instanceof Bag) { int r = x.v * 2; return r; } return 0; }",
    );
    assert!(refused_unknown(&e), "got {e:?}");
}
