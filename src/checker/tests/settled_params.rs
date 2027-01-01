//! The type parameters the receiver of a call settles: no argument binds one anew (DEC-914).

use super::support::*;
use crate::diagnostic::Diagnostic;

const CELL: &str = "
interface Put<T> { function put(T x): void; }
interface Other { function other(): void; }
open class Cell<T> implements Put<T> {
    public mutable T? v = null;
    function put(T x): void { this.v = x; }
    open function pair<U>(T x, U y): U { this.put(x); return y; }
    function pick<U>(U y): U { return y; }
    #[Invoke] function call<U>(T x, U y): U { return y; }
    IN
}
class Plain extends Cell { function fill(decimal d): void { this.put(d); } }
class Sub<T> extends Cell { SUB }
OUT
";

fn told(inside: &str, sub: &str, outside: &str) -> Vec<Diagnostic> {
    let src = CELL.replace("IN", inside).replace("SUB", sub);
    errors_of(&src.replace("OUT", outside))
}

#[test]
fn an_argument_gives_no_settled_type_parameter() {
    for (inside, sub, outside) in [
        ("function f(): void { this.put(1.5d); }", "", ""),
        (
            "function f(): void { var me = this; me.put(1.5d); }",
            "",
            "",
        ),
        ("function f(): int { return this.pair(1.5d, 2); }", "", ""),
        ("function f(): int { return this(1.5d, 2); }", "", ""),
        // The method's own `U` is another one than the `U` of the code around.
        (
            "",
            "",
            "function f<U>(Cell<U> c): decimal { return c.pair(1.5d, 2.5d); }",
        ),
        (
            "",
            "",
            "function f<U>(Cell<U> c): decimal { return c.pair<decimal>(1.5d, 2.5d); }",
        ),
        (
            "",
            "",
            "function f<U>(Cell<U> c): decimal { return c(1.5d, 2.5d); }",
        ),
        (
            "",
            "",
            "function f<U>(Cell<U> & Other c): decimal { return c.pair(1.5d, 2.5d); }",
        ),
        // A parent's method, its type parameter being the class's own.
        ("", "function f(): int { return parent.pair(1.5d, 2); }", ""),
        ("", "function f(): void { this.put(1.5d); }", ""),
        ("", "", "function f<T>(Cell<T> c): void { c.put(1.5d); }"),
        ("", "", "function f<A>(Cell<A> c): void { c.put(1.5d); }"),
        (
            "",
            "",
            "function f<A>(Cell<List<A>> c): void { c.put([1.5d]); }",
        ),
        ("", "", "function f<T>(Put<T> c): void { c.put(1.5d); }"),
        (
            "",
            "",
            "function f<T>(Put<T> & Other c): void { c.put(1.5d); }",
        ),
    ] {
        let errs = told(inside, sub, outside);
        let parent = |e: &Diagnostic| e.message.contains("no overload of `Cell.pair`");
        let found = |e: &Diagnostic| e.message.contains("argument 1 expects") || parent(e);
        assert!(errs.iter().any(found), "{inside}{sub}{outside}: {errs:?}");
    }
}

#[test]
fn what_is_of_the_settled_type_still_goes_in() {
    for (inside, sub, outside) in [
        (
            "function f(T x): int { this.put(x); return this.pair(x, 2); }",
            "",
            "",
        ),
        ("function f(T x): int { return this(x, 2); }", "", ""),
        ("", "function f(T x): void { this.put(x); }", ""),
        (
            "",
            "",
            "function f<A>(Cell<A> c, A x): string { c.put(x); return c.pair(x, \"b\"); }",
        ),
        (
            "",
            "",
            "function f<T>(Put<T> & Other c, T x): void { c.put(x); }",
        ),
        ("", "", "function f(Cell<decimal> c): void { c.put(1.5d); }"),
        // The method's own type parameter, named like the one of the code around.
        (
            "",
            "",
            "function f<U>(Cell<U> c, U x): int { return c.pair(x, 3) + c.pair<int>(x, 4) + c(x, 5); }",
        ),
        (
            "",
            "",
            "function f<U>(Cell<U> c, U x): U { return c.pair(x, x); }",
        ),
        ("", "function f(T x): int { return parent.pair(x, 2); }", ""),
        (
            "",
            "",
            "class Low extends Cell { function f(): int { return parent.pair(1.5d, 2); } }",
        ),
        (
            "",
            "",
            "function f<U>(Cell<U> c): int { return c.pick(3); }",
        ),
        (
            "",
            "",
            "function f<U>(Cell<U> & Other c): int { return c.pick(3); }",
        ),
        // No class between says what the `T` of `Cell` is: each call does (DEC-882).
        (
            "",
            "",
            "function f<T>(Plain p, T x): void { p.put(1.5d); p.put(x); }",
        ),
    ] {
        let errs = told(inside, sub, outside);
        assert!(errs.is_empty(), "{inside}{sub}{outside}: {errs:?}");
    }
}
