//! A parameter declared as a union with `string` owns the string it is given: native code frees it on every way out
//! of the function, and never takes a number for a string.

use super::hot_loops::{engines, program};
use crate::jit::handles::take_most_held;

/// A string of 45 characters, a new one in every round: too long for a slot, so each is a value to free.
const LONG: &str = "\"ab{i} long string number long string number\"";

#[test]
fn a_string_in_a_union_parameter_is_freed_on_every_way_out() {
    let unread = "function f(int|string x, int i): int { return i % 7; }";
    let passed_on = "function g(int|string y, int i): int { return i % 7; } \
                     function f(int|string x, int i): int { return g(x, i); }";
    let early = "class Q { constructor(public List<int|string> ps, public int n) {} \
                   function put(int|string v, bool on): Q { if (!on) { return new Q(this.ps, this.n); } \
                     return new Q(List.append(this.ps, v), this.n + 1); } } \
                 function f(int|string x, int i): int { Q q = new Q(new List<int|string>(), i % 7); \
                   return q.put(LONG, false).n + q.put(i, false).n * 0; }";
    let handed_over = "class Q { constructor(public int n) {} } \
                       function made(int|string v, int i): Q { Q q = new Q(i % 7); return q; } \
                       function f(int|string x, int i): int { return made(LONG, i).n + made(i, i).n * 0; }";
    let early_int = "class Q { constructor(public List<int|string> ps) {} \
                       function put(int|string v, int i): int { if (i >= 0) { return i % 7; } \
                         return List.length(List.append(this.ps, v)); } } \
                     function f(int|string x, int i): int { Q q = new Q(new List<int|string>()); return q.put(LONG, i) + q.put(i, i) - i % 7; }";
    let overwritten =
        "function f(int|string x, int i): int { mutable int|string y = x; y = i; return i % 7; }";
    let by_a_string = "function f(int|string x, int i): int { mutable int|string y = x; y = LONG; return i % 7; }";
    let thrown = "class BadError implements Error { constructor(public string message) {} } \
                  function g(int|string y, int i): int throws BadError { if (i >= 0) { throw new BadError(\"no\"); } return 1; } \
                  function f(int|string x, int i): int { try { return g(LONG, i); } catch (BadError e) { return i % 7; } }";
    let mut kept = Vec::new();
    for (what, functions) in [
        ("never read", unread),
        ("passed on and never read", passed_on),
        ("returned before it", early),
        ("an object handed over before it", handed_over),
        ("returned an int before it", early_int),
        ("overwritten by a number", overwritten),
        ("overwritten by a string", by_a_string),
        ("thrown past it", thrown),
    ] {
        let functions = format!(
            "{}\nfunction work(int n): int {{ mutable int t = 0; mutable int i = 0; \
               while (i < n) {{ t = t + f({LONG}, i) + f(i, i); i = i + 1; }} return t; }}",
            functions.replace("LONG", LONG)
        );
        let src = program(
            &["List", "Error"],
            &functions,
            "Output.printLine(\"{work(9000)}\");",
        );
        take_most_held();
        let (out, cache, _) = engines(&src);
        assert_eq!(out.as_deref(), Ok("53990\n"), "{what}");
        assert!(
            cache.hits > 0 && cache.redos == 0,
            "{what}: {} native",
            cache.hits
        );
        let held = take_most_held();
        if held > 6 {
            kept.push(format!("{what}: {held}"));
        }
    }
    assert!(kept.is_empty(), "values held at the end: {kept:?}");
}

/// A number whose word is that of a string still in use: freeing it would take the string away.
#[test]
fn a_number_in_a_union_parameter_is_never_freed_as_a_string() {
    let functions = format!(
        "function f(int|bool|string x, int i): int {{ return i % 7; }} \
         function work(int n): int {{ mutable int t = 0; mutable int i = 0; \
           while (i < n) {{ string a = {LONG}; string b = {LONG}; \
             t = t + f(i % 64, i) + f(true, i) + f(a, i); \
             string c = {LONG}; if (a == b && b == c) {{ t = t + String.length(a); }} i = i + 1; }} return t; }}"
    );
    let main = "Output.printLine(\"{work(3000)}\");";
    let (out, cache, _) = engines(&program(&["String"], &functions, main));
    assert_eq!(out.as_deref(), Ok("157872\n"));
    assert!(cache.hits > 0 && cache.redos == 0, "{} native", cache.hits);
}
