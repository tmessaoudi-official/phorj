//! A method reached through a class or an interface that dropped its parent's type parameter: nothing says what
//! a call passes or gets, so PHP is not asked where its strings would answer for it.

use super::{answers, program};
use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

/// One shape a program, with one sort of value: each is refused for itself.
const PUT: &str =
    "interface Put<T> { function put(T x, T y): bool; } interface Some extends Put {}";
const GET: &str = "interface Get<T> { function get(): T; } interface SomeGet extends Get {}
class Kept<T> implements SomeGet { constructor(private T v) {} function get(): T { return this.v; } }";
const GOT: &str = "function go(SomeGet a, SomeGet b): bool { return a.get() == b.get(); }";

#[test]
fn a_call_nothing_is_told_by_is_refused_where_php_would_guess() {
    let any = "class Any implements Some { constructor() {} function put<T>(T x, T y): bool { return x == y; } }";
    let heir =
        "open class Same<T> { constructor() {} function put(T x, T y): bool { return x == y; } }
class Heir extends Same implements Some { constructor() { parent.constructor(); } }";
    let below = "open class One<T> { constructor() {} open function put(T x, T y): bool { return false; } }
open class Mid extends One { constructor() { parent.constructor(); } }
class Below extends Mid { constructor() { parent.constructor(); } function put<T>(T x, T y): bool { return x == y; } }";
    // The method of another class, whose type parameter has the same letters.
    let picked =
        "open class One<T> { constructor() {} open function put(T x, T y): bool { return false; } }
open class Mid extends One { constructor() { parent.constructor(); } }
open class Eq<T> { constructor() {} open function put(T x, T y): bool { return x == y; } }
class Two extends Mid, Eq { use Eq.put; constructor() {} }";
    let diamond = "open class One<T> { constructor() {} open function put(T x, T y): bool { return false; } }
open class Mid extends One { constructor() { parent.constructor(); } }
open class Low<T> extends One { constructor() { parent.constructor(); } function put(T x, T y): bool { return x == y; } }
class Two extends Mid, Low { use Low.put; constructor() {} }";
    let some = "function go(Some s, decimal a, decimal b): bool { return s.put(a, b); }";
    let mid = "function go(Mid s, decimal a, decimal b): bool { return s.put(a, b); }";
    let handed = "function eq<U>(U a, U b): bool { return a == b; }
function go(SomeGet a, SomeGet b): bool { return eq(a.get(), b.get()); }";
    let bound = "function go<X: SomeGet>(X a, X b): bool { return a.get() == b.get(); }";
    let same = "go(new Kept(1.0d), new Kept(1.00d))";
    for (decls, e, want) in [
        ([PUT, any, some], "go(new Any(), 1.0d, 1.00d)", true),
        ([PUT, heir, some], "go(new Heir(), 1.0d, 1.00d)", true),
        (["", below, mid], "go(new Below(), 1.0d, 1.00d)", true),
        (["", picked, mid], "go(new Two(), 1.0d, 1.00d)", true),
        (["", diamond, mid], "go(new Two(), 1.0d, 1.00d)", true),
        ([GET, "", GOT], same, true),
        (
            [GET, "", GOT],
            "go(new Kept(1.50d), new Kept(\"1.50\"))",
            false,
        ),
        ([GET, "", handed], same, true),
        ([GET, "", bound], same, true),
        (
            [GET, "", GOT],
            "go(new Kept(b\"1\"), new Kept(\"1\"))",
            false,
        ),
        (
            [GET, "", GOT],
            "go(new Kept([7 => 1]), new Kept([\"7\" => 1]))",
            false,
        ),
    ] {
        let src = program("", &decls.join("\n"), &[(e, want)]);
        let out = format!("{want}\n");
        assert_eq!(cmd_treewalk(&src).expect("tree-walker runs"), out, "{e}");
        assert_eq!(cmd_run(&src).expect("vm runs"), out, "{e}");
        let err = cmd_transpile(&src).expect_err(e);
        assert!(err.contains("[E-TRANSPILE-EQUAL-UNCLEAR]"), "{e}: {err}");
        assert!(err.contains("type parameter of its parent"), "{e}: {err}");
    }
}

/// Without a value PHP holds as another, or without a question about one, the program is PHP as before.
#[test]
fn a_program_php_answers_right_is_not() {
    let decls = "
interface Put<T> { function put(T x, T y): bool; }
interface Some extends Put {}
interface Get<T> { function get(): T; }
interface SomeGet extends Get {}
class Any implements Some { constructor() {} function put<T>(T x, T y): bool { return x == y; } }
class Kept<T> implements SomeGet { constructor(private T v) {} function get(): T { return this.v; } }
function some(Some s, string a, string b): bool { return s.put(a, b); }
function got(SomeGet a, SomeGet b): bool { return a.get() == b.get(); }
";
    answers(
        "",
        decls,
        &[
            ("some(new Any(), \"1.0\", \"1.00\")", false),
            ("some(new Any(), \"1.0\", \"1.0\")", true),
            ("got(new Kept(1), new Kept(1))", true),
            ("got(new Kept([1, 2]), new Kept([1, 3]))", false),
        ],
    );
    let quiet = "
interface Put<T> { function put(T x): bool; }
interface Some extends Put {}
class Any implements Some { constructor() {} function put<T>(T x): bool { return true; } }
function some(Some s): bool { return s.put(1.5d); }
";
    answers(
        "",
        quiet,
        &[("some(new Any())", true), ("1.0d == 1.00d", true)],
    );
}

/// The same for what `Debug.dump` prints.
#[test]
fn a_dump_of_one_is_refused() {
    for (e, body) in [
        ("show(new Kept(1.0d))", "discard Debug.dump(a.get());"),
        ("show(new Kept([1 => 2]))", "discard Debug.dump([a.get()]);"),
    ] {
        let show = format!("function show(SomeGet a): bool {{ {body} return true; }}");
        let src = program(
            "import Core.DebugModule.Debug;",
            &format!("{GET}\n{show}"),
            &[(e, true)],
        );
        let (tree, vm) = (cmd_treewalk(&src), cmd_run(&src));
        assert_eq!(tree.expect("tree-walker runs"), vm.expect("vm runs"), "{e}");
        let err = cmd_transpile(&src).expect_err(e);
        assert!(err.contains("[E-TRANSPILE-DUMP-UNCLEAR]"), "{e}: {err}");
        assert!(err.contains("type parameter of its parent"), "{e}: {err}");
    }
}
