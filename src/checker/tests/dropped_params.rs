//! A parent's type parameter that a class or an interface does not declare: nobody knows what it is, so it is
//! none of the code around, whatever its name.

use super::support::*;

const DECLS: &str = "
open class Cell<T> {
    public mutable T? v = null;
    open function put(T x): void { this.v = x; }
    open function get(): T? { return this.v; }
    #[Invoke] function call(): T? { return this.v; }
    function each(T x, (T) => T by): T { return by(x); }
}
open class Two<K, T> { function two(K k, T x): void {} function two(K k): void {} function one(K k, T x): void {} }
open class Box<T> { constructor(public T w) {} }
open class Bare extends Box {}
open class Plain extends Cell { IN }
open class Same<T> extends Plain { SAME }
class Kept<T> extends Cell { KEPT }
interface Get<T> { function get(): T?; }
interface Some extends Get {}
interface Again<T> extends Some {}
interface Still<T> extends Get {}
class K<T> extends Cell implements Some {}
OUT
";

fn told(inside: [&str; 3], outside: &str) -> Vec<String> {
    let [plain, same, kept] = inside;
    let src = DECLS.replace("IN", plain).replace("SAME", same);
    let src = src.replace("KEPT", kept).replace("OUT", outside);
    errors_of(&src).into_iter().map(|e| e.message).collect()
}

#[test]
fn what_an_heir_says_nothing_of_is_no_type_parameter_of_the_code_around() {
    for outside in [
        "function f<T>(Plain p, T x): void { p.v = x; }",
        "function f<T>(Plain p, T x): T { return p.v ?? x; }",
        "function f<T>(Plain p, T x): T { return p.get() ?? x; }",
        "function f<T>(Plain p, T x): T { return p() ?? x; }",
        "function f<T>(Plain p, T x): T { return match (p) { Plain { v } => v ?? x }; }",
        "function f<T>(Plain p, T x): T { var Plain { v } = p; return v ?? x; }",
        "function f<T>(Plain & Some p, T x): T { return p.v ?? x; }",
        "function f<T>(T x): Bare { return new Bare(x); }",
        // The class between says nothing of it, so the argument of `Same` is another one.
        "function f(Same<int> s): int { return s.get() ?? 0; }",
        "function f(Same<int> s): int { return s.v ?? 0; }",
        "function f(Same<int> s): void { s.v = 1; }",
        // An interface that extends a generic one.
        "function f<T>(Some s, T x): T { return s.get() ?? x; }",
        "function f(Again<int> s): int { return s.get() ?? 0; }",
    ] {
        let told = told(["", "", ""], outside);
        assert!(!told.is_empty(), "{outside}");
    }
}

#[test]
fn nor_of_a_method_or_a_class_of_its_own() {
    assert!(told(["", "", ""], "").is_empty());
    for inside in [
        ["function m<T>(T x): T { return this.v ?? x; }", "", ""],
        ["function m<T>(T x): T { return this.get() ?? x; }", "", ""],
        [
            "function m<T>(T x): T { return parent.get() ?? x; }",
            "",
            "",
        ],
        // One call binds it to one type, by `parent` too.
        [
            "function m(): void { discard parent.each(1, function(string s) => s); }",
            "",
            "",
        ],
        [
            "function m(int? n): void { discard parent.each(n, function(int i) => i); }",
            "",
            "",
        ],
        // The other type parameter of the same parent is declared, so it is settled.
        [
            "",
            "",
            "} class Half<K> extends Two { function m(): void { parent.one(1, 2); }",
        ],
        [
            "",
            "",
            "} class Half<K> extends Two { function m(): void { parent.two(1, 2); }",
        ],
        [
            "",
            "",
            "} class Half<K> extends Two { function m(): void { this.two(1, 2); }",
        ],
        ["", "function m(T x): T { return this.get() ?? x; }", ""],
        ["", "function m(T x): T { return parent.get() ?? x; }", ""],
        [
            "",
            "function m(T x): T { return parent(Cell).get() ?? x; }",
            "",
        ],
    ] {
        assert!(!told(inside, "").is_empty(), "{inside:?}");
    }
}

#[test]
fn what_says_it_still_passes() {
    assert_eq!(told(["", "", ""], ""), Vec::<String>::new());
    for (inside, outside) in [
        (
            ["", "", "function m(T x): T { this.put(x); parent.put(x); return parent.get() ?? x; }"],
            "function g(Kept<int> k): int { k.put(1); k.v = 2; return (k.get() ?? 0) + (k.v ?? 0) + (k() ?? 0); }",
        ),
        (
            ["", "", "} class Half<K> extends Two { function m(K k): void { parent.one(k, 2); parent.two(k, 2); this.two(k, 2); }"],
            "",
        ),
        // Each call of an inherited method binds it (DEC-882).
        (
            ["function m<T>(T x): T { parent.put(x); parent.put(1); return parent.each(x, function(T y) => y); }", "", ""],
            "",
        ),
        (
            ["function put<T>(T x): void { parent.put(x); }", "", ""],
            "",
        ),
        (
            ["function m(): void { this.put(1); this.put(1.5d); }", "", ""],
            "function f(Plain p): int { p.put(1); p.put(1.5d); return p.each(1, function(int i) => i + 1); }
             function g<T>(Plain p, T x): T { p.put(x); return p.each(x, function(T y) => y); }
             function h(Same<int> s): void { s.put(1); var got = s.get(); s.put(got); }",
        ),
        (
            ["", "", ""],
            "function f(Still<int> s): int { return s.get() ?? 0; }
             function g(): Some { K<int> k = new K(); return k; }",
        ),
    ] {
        assert_eq!(told(inside, outside), Vec::<String>::new(), "{inside:?} {outside}");
    }
}
