//! A class or an interface that redeclares, implements or inherits a member whose type is a parent's type
//! parameter nobody here can name (`dropped_params.rs`): a use through the one that dropped it may put any
//! value there, so no type given to it here would hold.

use super::support::*;

const DECLS: &str = "
open class Cell<T> { public mutable T? v = null; open function put(T x): void { this.v = x; } open function get(): T? { return this.v; } }
open class Plain extends Cell {}
open class Mid<T> extends Cell {}
open class Box<T> { protected mutable T? held = null; T? w { get => this.held; } }
open class Bare extends Box {}
open class Full<T> extends Box {}
interface Put<T> { function put(T x): void; }
interface Some extends Put {}
interface Still<T> extends Put {}
interface Get<T> { function get(): T?; }
interface SomeGet extends Get {}
interface Hold<T> { function cell(): Mid<T>; function list(): List<T>; }
interface SomeHold extends Hold {}
";

fn told(decl: &str) -> Vec<(String, String, String)> {
    let all = errors_of(&format!("{DECLS}{decl}")).into_iter();
    all.map(|e| {
        (
            e.code.unwrap_or_default().to_string(),
            e.message,
            e.hint.unwrap_or_default(),
        )
    })
    .collect()
}

/// `decl` has one error, of `code`, whose message and hint have those words.
fn refused(decl: &str, code: &str, words: &str, hint: &str) {
    let told = told(decl);
    let [(c, message, h)] = told.as_slice() else {
        panic!("{decl}: {told:?}");
    };
    assert_eq!(c, code, "{decl}: {message}");
    assert!(message.contains(words), "{decl}: {message}");
    assert!(h.contains(hint), "{decl}: {h}");
}

#[test]
fn an_inherited_method_of_it_is_no_answer_to_an_interface() {
    let sig = "does not match interface";
    for iface in ["Get", "Put", "Still"] {
        let decl = format!("class S<T> extends Plain implements {iface}<T> {{}}");
        refused(
            &decl,
            "E-IFACE-SIG",
            sig,
            "nothing here can name the `T` that",
        );
    }
    let plain = "interface Num { function get(): int?; } class S extends Plain implements Num {}";
    refused(
        plain,
        "E-IFACE-SIG",
        sig,
        "nothing here can name the `T` that `get`",
    );
}

#[test]
fn nor_is_a_method_of_the_class_where_the_interface_dropped_it() {
    let sig = "does not match interface";
    let hint = "`Some";
    for decl in [
        "class S<T> implements Some { public mutable T? v = null; function put(T x): void { this.v = x; } }",
        "class S implements Some { function put(int x): void {} }",
        "class S implements SomeGet { function get(): int? { return 1; } }",
        "class S<T> implements SomeHold { function cell(): Mid<int> { return new Mid(); } function list(): List<T> { return new List<T>(); } }",
        "interface Twin<T> { function or(T x): T; } interface SomeTwin extends Twin {} class S implements SomeTwin { function or<T>(T x): int { return 1; } }",
        "interface Low<T> extends Some {} class S<T> implements Low<T> { function put(T x): void {} }",
        // By two ways, one of which says nothing of it.
        "interface Low<T> extends Still, Some {} class S<T> implements Low<T> { function put(T x): void {} }",
        "interface Low<T> extends Some, Still {} class S<T> implements Low<T> { function put(T x): void {} }",
    ] {
        refused(decl, "E-IFACE-SIG", sig, hint);
    }
    // The one to change is the one that dropped it, however far up.
    let far =
        "interface M<T> extends Some {} interface Low<T> extends M { function put(T x): void; }";
    refused(
        far,
        "E-IFACE-SIG",
        "which `M` has",
        "declare it in `Some` and",
    );
}

/// A call through the interface is checked for no bound, so the method behind it may ask none.
#[test]
fn nor_is_one_that_asks_a_bound_of_it() {
    let decls = "interface Sp { function sp(): string; } open class Ba<T: Sp> { function put(T x): void {} }";
    for class in [
        "class S implements Some { function put<T: Sp>(T x): void {} }",
        "class S extends Ba implements Some {}",
        "interface M<T> extends Some {} class S implements M<int> { function put<T: Sp>(T x): void {} }",
    ] {
        let decl = format!("{decls} {class}");
        refused(&decl, "E-IFACE-SIG", "asks `T: Sp`", "`Some` does not declare");
    }
    // The one a call is checked for is what has to hold, not another of the same parameter.
    let both =
        "interface Two<T, U> { function two((T, U) x): void; } interface One<U> extends Two {}
        open class Low<U: Sp> { function two<T>((T, U) x): void {} }
        class S<U: Sp> extends Low implements One<U> {}";
    assert_eq!(told(&format!("{decls} {both}")), []);
    let fine = "class S implements Some { function put<T, R: Sp>(T x): void {} function other<T: Sp>(T x): void {} }";
    assert_eq!(told(&format!("{decls} {fine}")), []);
}

/// Nor may a method picked from another class, where the ancestor a call is checked against asks less.
#[test]
fn a_picked_method_asks_no_more_than_the_ancestor() {
    let decls = "interface Sp { function sp(): string; } interface More extends Sp {}
        open class Free<T> { open function put(T x): void {} } open class Mine extends Free {}
        open class Ba<T: Sp> { open function put(T x): void {} } open class Less extends Ba {}
        open class Bm<T: More> { open function put(T x): void {} }";
    for class in [
        "class S extends Mine, Ba { use Ba.put; }",
        "class S extends Mine, Less { use Less.put; }",
        "class S extends Free, Ba { use Ba.put; }",
        "class S extends Less, Bm { use Bm.put; }",
    ] {
        let words = if class.contains("Bm") {
            "adds the bound `T: More`"
        } else {
            "adds the bound `T: Sp`"
        };
        refused(
            &format!("{decls} {class}"),
            "E-OVERRIDE-SIG",
            words,
            "both classes",
        );
    }
    for class in [
        "class S extends Mine, Ba { use Mine.put; }",
        "class S extends Less, Bm { use Less.put; }",
        "open class Bs<T: Sp> { open function put(T x): void {} } class S extends Less, Bs { use Bs.put; }",
    ] {
        assert_eq!(told(&format!("{decls} {class}")), [], "{class}");
    }
}

#[test]
fn an_interface_cannot_declare_it_again() {
    for decl in [
        "interface Low extends Some { function put(int x): void; }",
        "interface Low<T> extends Some { function put(T x): void; }",
        "interface Low<T> extends Still, Some { function put(T x): void; }",
    ] {
        refused(
            decl,
            "E-IFACE-SIG",
            "redeclares `put`, which `Some` has",
            "declare it in `Some` and",
        );
    }
    refused(
        "interface Low extends SomeGet { function get(): int?; }",
        "E-IFACE-SIG",
        "redeclares `get`",
        "declare it in `SomeGet` and",
    );
    // An object takes values of its type argument: whoever has it as another one puts any there.
    let low = "interface Low extends SomeHold { function cell(): Mid<int>; }";
    refused(
        low,
        "E-IFACE-SIG",
        "redeclares `cell`",
        "declare it in `SomeHold` and",
    );
}

#[test]
fn a_field_or_a_hook_of_it_cannot_be_declared_again() {
    let hint = "nothing here can name the `T`";
    for decl in [
        "class S extends Cell { public mutable int? v = null; }",
        "class S<T> extends Plain { public mutable T? v = null; }",
        "trait Holds { public mutable int? v = null; } class S extends Cell { use Holds; }",
        "class S extends Box { int? w { get => 3; } }",
        "class S<T> extends Bare { T? w { get => null; } }",
    ] {
        refused(decl, "E-FIELD-OVERRIDE", "parent's T?", hint);
    }
    // One it declares keeps its type too.
    let other = "class S<T> extends Cell { public mutable int? v = null; }";
    refused(
        other,
        "E-FIELD-OVERRIDE",
        "`Cell` declares it as `T?`",
        "declare it as `T?`",
    );
}

#[test]
fn a_field_or_a_hook_has_one_type_by_every_way() {
    const FIELD: &str = "open class Kept<T> { public mutable T? v = null; }
open class Full<T> extends Kept {} open class Bare extends Kept {}";
    const HOOK: &str = "open class Kept<T> { T? v { get => null; } }
open class Full<T> extends Kept {} open class Bare extends Kept {}";
    for decls in [FIELD, HOOK] {
        for parents in ["Full, Bare", "Bare, Full"] {
            let src = format!("{decls} class S<T> extends {parents} {{}}");
            let told = errors_of(&src);
            let [e] = told.as_slice() else {
                panic!("{src}: {told:?}");
            };
            assert_eq!(e.code, Some("E-MI-FIELD-CONFLICT"), "{}", e.message);
            assert!(e.message.contains("once as `parent's T?`"), "{}", e.message);
            let hint = e.hint.clone().unwrap_or_default();
            assert!(hint.contains("declare `T` in each parent"), "{hint}");
        }
        for class in ["S extends Full, Bare", "S<T> extends Full, Other"] {
            let src = format!("{decls} open class Other<T> extends Kept {{}} class {class} {{}}");
            assert!(errors_of(&src).is_empty(), "{src}: {:?}", errors_of(&src));
        }
    }
}

#[test]
fn what_names_it_passes() {
    for decl in [
        "",
        "class S<T> extends Mid implements Get<T>, Put<T>, Still<T> {}",
        // The method takes what the call gives it.
        "class S implements Some { function put<T>(T x): void {} }",
        "class S extends Plain implements Some, SomeGet {}",
        // What it returns is of a type nobody names here either.
        "class S<T> implements SomeGet { function get(): T? { return null; } }",
        "class S<U> implements SomeGet { function get(): U? { return null; } }",
        "interface Low<U> extends SomeGet { function get(): U?; } class S implements Low<int> { function get(): int? { return 1; } }",
        "class S<T> extends Mid implements SomeGet {}",
        "interface Low<T> extends Still { function put(T x): void; }",
        // No type says `Put` alone, so nothing calls it but by `Low` (DEC-856).
        "interface Low extends Put { function put(int x): void; } class S implements Low { function put(int x): void {} }",
        "class S<T> extends Mid { public mutable T? v = null; }",
        // A method that takes any type overrides one that takes the unknown one, and may return it.
        "open class One<T> { open function id(T x): T { return x; } }
         class S extends One { function id<T>(T x): T { return x; } }",
        "class S<T> extends Full { T? w { get => null; } }",
    ] {
        assert!(told(decl).is_empty(), "{decl}: {:?}", told(decl));
    }
}

#[test]
fn a_generic_override_returns_what_it_was_given() {
    for method in [
        "id<T>(T x): int { return 1; }",
        "id<T, U>(T x): List<T> { return [x]; }",
    ] {
        let decl = format!("open class One<T> {{ open function id(T x): T {{ return x; }} }} class S extends One {{ function {method} }}");
        refused(
            &decl,
            "E-OVERRIDE-SIG",
            "returns",
            "nothing here can name the `T`",
        );
    }
}
