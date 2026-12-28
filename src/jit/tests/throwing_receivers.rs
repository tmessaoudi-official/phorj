//! The object a method is called on, when nothing else holds it and the method throws: freed where the throw is
//! seen, once, and never while the exception still needs a part of it.

use super::hot_loops::{engines, program};
use crate::jit::handles::take_most_held;

/// Runs `f(i)` 9,000 times, where the 45-character string of the object is a new one in every round: the sum, the
/// native calls, the repeated ones, and the values still held at the end.
fn rounds(functions: &str) -> (String, u64, u64, usize) {
    let src = program(
        &["String", "Error"],
        &format!(
            "class BadError implements Error {{ constructor(public string message) {{}} \
               function raise(): int throws BadError {{ throw this; }} }}\n{functions}\n\
             function work(int n): int {{ mutable int t = 0; mutable int i = 0; \
               while (i < n) {{ t = t + f(i); i = i + 1; }} return t; }}"
        ),
        "Output.printLine(\"{work(9000)}\");",
    );
    take_most_held();
    let (out, cache, _) = engines(&src);
    let out = out.expect("the program runs");
    (out, cache.hits, cache.redos, take_most_held())
}

const LONG: &str = "\"ab{i} long string number long string number\"";

#[test]
fn a_temporary_object_whose_method_throws_is_freed() {
    let functions = "class Q { constructor(public string name) {} \
           function go(int i): int throws BadError { if (i % 3 == 0) { throw new BadError(\"no\"); } return i % 7; } } \
         function f(int i): int { try { Q q = new Q(\"q\"); return new Q(LONG).go(i) + q.go(1) - 1; } catch (BadError e) { return 5; } }";
    let (out, hits, redos, held) = rounds(&functions.replace("LONG", LONG));
    assert_eq!(out, "32996\n");
    assert!(hits > 0 && redos == 0, "{hits} native, {redos} repeated");
    assert!(held <= 6, "{held} values held at the end");
}

/// The exception takes a string, or itself, out of the object that is freed.
#[test]
fn an_exception_made_of_the_object_is_whole_in_the_catch() {
    let from_field = "class Q { constructor(public string name) {} \
           function go(int i): int throws BadError { if (i >= 0) { throw new BadError(this.name); } return 1; } } \
         function f(int i): int { try { if (i < 0) { Q q = new Q(LONG); return q.go(i); } return new Q(LONG).go(i); } \
           catch (BadError e) { string a = LONG; string b = LONG; if (e.message == a && a == b) { return 1; } return 0; } }";
    let itself = "function f(int i): int { try { if (i < 0) { BadError q = new BadError(LONG); return q.raise(); } return new BadError(LONG).raise(); } \
           catch (BadError e) { string a = LONG; string b = LONG; if (e.message == a && a == b) { return 1; } return 0; } }";
    let held_error = "class Q { constructor(public BadError inner) {} \
           function go(int i): int throws BadError { if (i >= 0) { throw this.inner; } return 1; } } \
         function f(int i): int { try { if (i < 0) { Q q = new Q(new BadError(LONG)); return q.go(i); } return new Q(new BadError(LONG)).go(i); } \
           catch (BadError e) { string a = LONG; string b = LONG; if (e.message == a && a == b) { return 1; } return 0; } }";
    for (what, functions) in [
        ("a string of it", from_field),
        ("itself", itself),
        ("an exception in it", held_error),
    ] {
        let (out, hits, redos, held) = rounds(&functions.replace("LONG", LONG));
        assert_eq!(out, "9000\n", "{what}");
        // Native code does not take the last two today: it never throws an object it was only lent.
        assert_eq!(hits > 0, what == "a string of it", "{what}");
        assert!(
            redos == 0 && held <= 6,
            "{what}: {redos} repeated, {held} held"
        );
    }
}
