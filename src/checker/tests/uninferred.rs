//! Checker tests: GENERIC-WILDCARD-ALIAS. A type argument nothing names used to be the wildcard,
//! which binds to any argument, so one `new Bag()` could be used as a `Bag<int>` and a
//! `Bag<float>` and the three legs did three different things. A class construction now takes it
//! from the position's declared type or is refused; a `var` cannot take a type that holds one; and a
//! merge (match, `if`, literals, a generic binding, `??`) takes the concrete argument over it.

use super::support::*;

const DECLS: &str =
    "class Bag<T> { mutable int n = 0; function put(T x): void { this.n = this.n + 1; } } \
                     class Box<T> { constructor(public T v) {} } \
                     enum Opt<T> { Some(T v), None() } \
                     function wrap<T>(T x): T { return x; } \
                     function takeInt(Bag<int> b): int { return b.n; } \
                     function pick<T>(T a, T b): T { return b; } \
                     function maybe<T>(T x): T? { return x; } \
                     class Cell<T> { constructor(public mutable T v) {} \
                     function swap(T x): T { this.v = x; return x; } }";

const CODE: &str = "E-GENERIC-UNINFERRED";

fn codes(body: &str) -> Vec<(Option<&'static str>, String)> {
    errors_of(&format!("{DECLS} {body}"))
        .into_iter()
        .map(|d| (d.code, d.message))
        .collect()
}

fn refused(body: &str) -> bool {
    codes(body).iter().any(|(c, _)| *c == Some(CODE))
}

#[test]
fn a_class_construction_nothing_names_is_refused() {
    for body in [
        // the review's program: one instance bound at two instantiations
        "function main(): void { var b = new Bag(); Bag<int> c = b; Bag<float> d = b; }",
        // and with no alias at all: two element types into one bag
        "function main(): void { var b = new Bag(); b.put(7); b.put(\"x\"); }",
        // a generic parameter is no declared type: the wildcard would flow through it
        "function main(): void { Bag<int> b = wrap(new Bag()); }",
        // nor is an inferred binding of another construction
        "function main(): void { var x = new Box(new Bag()); }",
    ] {
        assert!(
            refused(body),
            "expected {CODE} for {body:?}, got {:?}",
            codes(body)
        );
    }
}

#[test]
fn a_declared_type_fills_the_argument() {
    for body in [
        "function main(): void { Bag<int> b = new Bag(); b.put(1); }",
        "function main(): void { Bag<int>? b = new Bag(); }",
        "function main(): void { mutable Bag<int> b = new Bag(); b = new Bag(); }",
        "function mk(): Bag<int> { return new Bag(); } function main(): void {}",
        "function main(): void { int n = takeInt(new Bag()); }",
        "function main(): void { List<Bag<int>> l = [new Bag()]; }",
        "function main(): void { Map<string, Bag<int>> m = [\"a\" => new Bag()]; }",
        "function main(): void { var f = function(): Bag<int> => new Bag(); }",
        "class Holder { mutable Bag<int> b = new Bag(); static mutable Bag<string> s = new Bag(); \
         function reset(): void { this.b = new Bag(); } } function main(): void {}",
        // inside a generic class the enclosing parameter fills it
        "class Pair<T> { Bag<T> inner = new Bag(); } function main(): void {}",
    ] {
        let c = codes(body);
        assert!(c.is_empty(), "expected clean for {body:?}, got {c:?}");
    }
}

#[test]
fn a_declared_type_never_overrides_an_inferred_argument() {
    let c = codes("function main(): void { Box<string> b = new Box(1); }");
    assert!(
        !c.is_empty() && c.iter().all(|(code, _)| *code != Some(CODE)),
        "expected the ordinary mismatch, got {c:?}"
    );
}

#[test]
fn a_var_cannot_take_a_type_nothing_names() {
    for body in [
        "function main(): void { mutable var o = new None(); o = new Some(\"x\"); Opt<int> q = o; }",
        "function main(): void { var xs = [new None()]; }",
        // a class field can be written through the immutable binding
        "function main(): void { var b = new Box(new None()); }",
    ] {
        assert!(refused(body), "expected {CODE} for {body:?}, got {:?}", codes(body));
    }
    for body in [
        "function main(): void { Opt<int> n = new None(); }",
        "function main(): void { var s = new Some(1); }",
        // an immutable enum value holds no value of the missing argument
        "function main(): void { var n = new None(); Opt<int> a = n; Opt<string> b = n; }",
        "function main(): void { var t = (new None(), 1); }",
        "function f(int x): Opt<int> { return match (x) { 0 => new None(), default => new Some(x), }; } function main(): void {}",
    ] {
        let c = codes(body);
        assert!(c.is_empty(), "expected clean for {body:?}, got {c:?}");
    }
}

#[test]
fn an_earlier_error_is_not_reported_again() {
    let c = codes("function main(): void { var a = new Box(missing); var b = a; }");
    assert_eq!(c.len(), 1, "expected only the unknown name, got {c:?}");
}

#[test]
fn a_merge_takes_the_concrete_argument_not_the_wildcard() {
    // Each merged an `Opt<?>` with an `Opt<string>` and kept the wildcard, which then bound to
    // `Opt<int>`: the `string` reached `v + 1` and the legs split.
    for body in [
        "function main(): void { int k = 2; Opt<int> q = match (k) { 1 => new None(), default => new Some(\"x\"), }; }",
        "function main(): void { int k = 2; Opt<int> q = match (k) { 1 => new Some(\"x\"), default => new None(), }; }",
        "function main(): void { bool c = true; Opt<int> q = if (c) { new None() } else { new Some(\"x\") }; }",
        "function main(): void { Opt<int> q = [new None(), new Some(\"x\")][1]; }",
        "function main(): void { Map<string, Opt<int>> m = [\"a\" => new None(), \"b\" => new Some(\"x\")]; }",
        "function main(): void { Opt<int> q = pick(new None(), new Some(\"x\")); }",
        // the wildcard under an optional, merged with an optional and with a plain value
        "function main(): void { Opt<int>? q = [maybe(new None()), maybe(new Some(\"x\"))][0]; }",
        "function main(): void { Opt<int>? q = [maybe(new None()), new Some(\"x\")][0]; }",
        // `??` merges its two sides too: a plain default, then an optional one
        "function main(): void { Opt<int> q = maybe(new None()) ?? new Some(\"x\"); }",
        "function main(): void { Opt<int>? q = maybe(new None()) ?? maybe(new Some(\"x\")); }",
    ] {
        let c = codes(body);
        assert!(
            c.iter().any(|(_, m)| m.contains("Opt<string>")),
            "expected the `Opt<string>` mismatch for {body:?}, got {c:?}"
        );
    }
    // a class instantiated at a type holding a wildcard is as un-inferred as a missing argument
    let body = "function main(): void { Opt<int> q = new Cell(new None()).swap(new Some(\"x\")); }";
    assert!(
        refused(body),
        "expected {CODE} for {body:?}, got {:?}",
        codes(body)
    );
    for body in [
        "function main(): void { int k = 2; Opt<int> q = match (k) { 1 => new None(), default => new Some(2), }; }",
        "function main(): void { Opt<int> q = [new None(), new Some(2)][1]; }",
        "function main(): void { Opt<int> q = pick(new None(), new Some(2)); }",
        "function main(): void { var q = pick(new Some(2), new None()); }",
        "function main(): void { Cell<Opt<int>> c = new Cell(new None()); Opt<int> q = c.swap(new Some(2)); }",
        "function main(): void { Opt<int> q = maybe(new None()) ?? new Some(2); }",
        "function main(): void { Opt<int>? q = maybe(new Some(2)) ?? maybe(new None()); }",
    ] {
        let c = codes(body);
        assert!(c.is_empty(), "expected clean for {body:?}, got {c:?}");
    }
}
