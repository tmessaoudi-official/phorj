//! Checker tests: one type is limited to `MAX_TYPE_PARTS` parts, and an alias chain has no length limit.

use super::support::*;

fn codes(src: &str) -> Vec<Option<&'static str>> {
    errors_of(src).into_iter().map(|d| d.code).collect()
}

/// 40 steps would need a type of a million million parts; the first one over the limit is refused, once.
#[test]
fn a_type_that_doubles_at_each_step_is_refused() {
    let calls: String = (1..40)
        .map(|i| format!("var a{i} = f(a{}); ", i - 1))
        .collect();
    let pairs: String = (1..40)
        .map(|i| format!("var a{i} = (a{0}, a{0}); ", i - 1))
        .collect();
    let aliases: String = (1..40)
        .map(|i| format!("type A{i} = (A{0}, A{0}); ", i - 1))
        .collect();
    let nested: String = (1..40)
        .map(|i| format!("var a{i} = give(new D(a{})); ", i - 1))
        .collect();
    for (name, src) in [
        (
            "calls",
            format!("function f<T>(T s): (T, T) {{ return (s, s); }} function main(): void {{ var a0 = 1; {calls} }}"),
        ),
        (
            "literals",
            format!("function main(): void {{ var a0 = 1; {pairs} }}"),
        ),
        (
            "aliases",
            format!("type A0 = int; {aliases} function g(A39 x): void {{ }} function h(A38 x): void {{ }}"),
        ),
        (
            "interface",
            format!(
                "interface Source<T> {{ function get(): T; }} \
                 class D<T> implements Source<(T, T)> {{ constructor(private T v) {{}} public function get(): (T, T) {{ return (this.v, this.v); }} }} \
                 function give<T>(Source<T> s): T {{ return s.get(); }} \
                 function main(): void {{ var a0 = 1; {nested} }}"
            ),
        ),
    ] {
        assert_eq!(codes(&src), vec![Some("E-TYPE-TOO-LARGE")], "{name}");
    }
}

/// An alias whose type is wrong but not too large reports its errors once, however often it is used.
#[test]
fn a_chain_of_wrong_aliases_is_expanded_once() {
    let aliases: String = (1..60)
        .map(|i| format!("type A{i} = A{0} | (A{0} | bool); ", i - 1))
        .collect();
    let uses: String = (0..60)
        .map(|i| format!("function g{i}(A59 x): void {{ }} "))
        .collect();
    let src = format!("type A0 = int | string; {aliases} {uses}");
    let found = codes(&src);
    assert!(
        found.iter().all(|c| *c == Some("E-UNION-MEMBER")),
        "{found:?}"
    );
    assert!(!found.is_empty() && found.len() < 500, "{}", found.len());
}

#[test]
fn a_type_under_the_limit_is_clean() {
    let pairs: String = (1..9)
        .map(|i| format!("var a{i} = (a{0}, a{0}); ", i - 1))
        .collect();
    let e = errors_of(&format!("function main(): void {{ var a0 = 1; {pairs} }}"));
    assert!(e.is_empty(), "{e:?}");
}
