//! An instance seen as its generic parent: the static type numbers the parent's type parameters, the
//! instance's class its own.

use super::*;

/// `Named` has the parent's `T` second; `self` gives the instance as the parent.
const NAMED: &str = "
open class Box<T> { constructor(public T v) {} function self(): Box<T> { return this; } }
class Named<K, T> extends Box { constructor(public K k, T v) { parent.constructor(v); } }
class Hold<T> { constructor(public Box<T> b) {} }
function same<T>(Box<T> a, Box<T> b): bool { return a == b; }
function named(string k): Box<decimal> { return new Named(k, 5d).self(); }
function texts(string v): Box<string> { return new Named(5.0d, v).self(); }
function keyed(decimal k): Box<string> { return new Named(k, \"1.0\").self(); }
";

#[test]
fn an_instance_seen_as_its_parent_is_compared_by_its_own_type_parameters() {
    answers(
        "import Core.List;
import Core.Map;",
        NAMED,
        &[
            ("named(\"1.0\") == named(\"1.00\")", false),
            ("named(\"1.0\") == named(\"1.0\")", true),
            ("texts(\"1.0\") == texts(\"1.00\")", false),
            ("keyed(1.0d) == keyed(1.00d)", true),
            ("same(named(\"1.0\"), named(\"1.00\"))", false),
            ("same(keyed(1.0d), keyed(1.00d))", true),
            ("[named(\"1.0\")] == [named(\"1.00\")]", false),
            ("List.contains([named(\"1.0\")], named(\"1.00\"))", false),
            ("List.contains([keyed(1.0d)], keyed(1.00d))", true),
            (
                "Map.containsValue([1 => named(\"1.0\")], named(\"1.00\"))",
                false,
            ),
            (
                "new Hold(named(\"1.0\")) == new Hold(named(\"1.00\"))",
                false,
            ),
            ("new Hold(keyed(1.0d)) == new Hold(keyed(1.00d))", true),
            ("new Box(1.0d) == new Box(1.00d)", true),
            ("new Box(\"1.0\") == new Box(\"1.00\")", false),
        ],
    );
}

/// The same where nothing in the program says what `K` is but that it is text.
#[test]
fn one_that_nothing_php_loses_was_given_is_no_decimal() {
    answers(
        "",
        "
open class Box<T> { constructor(public T v) {} function self(): Box<T> { return this; } }
class Named<K, T> extends Box { constructor(public K k, T v) { parent.constructor(v); } }
",
        &[
            (
                "new Named(\"1.0\", 5d).self() == new Named(\"1.00\", 5d).self()",
                false,
            ),
            (
                "new Named(\"1.0\", 5d).self() == new Named(\"1.0\", 5.0d).self()",
                true,
            ),
        ],
    );
}

/// `Plain` says nothing of the `T` of `Box`, so the `T` of `Two` is another one: what `Two` was given
/// for its own says nothing of what it inherits.
#[test]
fn a_parents_type_parameter_a_class_between_drops_is_not_the_heirs_of_that_name() {
    let of = |rest: &str| {
        format!(
            "open class Box<T> {{ public mutable T? v = null; constructor() {{}} function put(T x): void {{ this.v = x; }} }}
open class Mid{rest}"
        )
    };
    answers(
        "",
        &of(" extends Box { constructor() { parent.constructor(); } }
class Two<T> extends Mid { constructor(public T k) { parent.constructor(); } }
function two(decimal k, string v): Two<decimal> { Two<decimal> w = new Two(k); w.put(v); return w; }"),
        &[
            ("two(5d, \"1.0\") == two(5d, \"1.00\")", false),
            ("two(5d, \"1.0\") == two(5.0d, \"1.0\")", true),
        ],
    );
    answers(
        "",
        &of("<T> extends Box { constructor() { parent.constructor(); } }
class Two<T> extends Mid { constructor(public T k) { parent.constructor(); } }
function two(decimal k, decimal v): Two<decimal> { Two<decimal> w = new Two(k); w.put(v); return w; }"),
        &[("two(5d, 1.0d) == two(5.0d, 1.00d)", true)],
    );
}
