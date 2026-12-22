//! A constructor parameter that is not a field may share a field's name and have another type.

use crate::{agrees, program};

#[test]
fn a_plain_parameter_does_not_change_a_fields_type() {
    let class = "class Q { public int n; public bool b; \
                 constructor(string n, string b) { this.n = String.length(n); this.b = b == \"on\"; } }";
    let main = "Q q = new Q(\"five5\", \"on\"); Output.printLine(\"{q.n + 1} {q.b}\");";
    agrees(&program(&["Core.String"], class, main), "6 true\n");
}

#[test]
fn a_traits_plain_parameter_does_not_change_a_fields_type() {
    let types =
        "trait Counted { public int n; constructor(string n) { this.n = String.length(n); } }\n\
                 class Q { use Counted; function next(): int { return this.n + 1; } }";
    let main = "Q q = new Q(\"five5\"); Output.printLine(\"{q.n + 1} {q.next()}\");";
    agrees(&program(&["Core.String"], types, main), "6 6\n");
}

#[test]
fn a_promoted_parameter_is_still_a_field() {
    let class = "class Q { constructor(public string s, public bool b, public int n) {} }";
    let main = "Q q = new Q(\"5\", true, 5); Output.printLine(\"{q.s + \"1\"} {q.b} {q.n + 1}\");";
    agrees(&program(&[], class, main), "51 true 6\n");
}
