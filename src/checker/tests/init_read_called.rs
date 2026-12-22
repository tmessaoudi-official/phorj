//! `E-INIT-READ-BEFORE-SET` through a call (DEC-633): the check follows a call on `this` and a hook, and
//! counts the `mutable` fields they set on every path that comes back.

use super::support::*;

fn rejected(src: &str) -> bool {
    let errs = errors_of(src);
    assert!(
        errs.iter()
            .all(|e| e.code == Some("E-INIT-READ-BEFORE-SET")),
        "{errs:?}\n{src}"
    );
    !errs.is_empty()
}

/// `C`'s initializer calls `helper`, then reads `m`, which nothing else has set when it runs.
fn calling(members: &str) -> String {
    format!(
        "open class A {{ mutable int m = seed(); constructor(int z) {{}} }}
open class B extends A {{ mutable bool ok = true; constructor() {{ parent.constructor(5); }} }}
class C extends B {{ int c0 = this.helper(); int c = this.m + 10; {members} }}
function seed(): int {{ return 1; }} function take(C c): int {{ return 0; }} function flag(): bool {{ return true; }}
function main(): void {{}}"
    )
}

#[test]
fn a_called_method_that_does_not_set_the_field_is_no_excuse() {
    for members in [
        "function helper(): int { return 0; }",
        "function helper(): int { if (flag()) { this.m = 1; } return 0; }",
        "function helper(): int { if (flag()) { return 1; } this.m = 1; return 0; }",
        "function helper(): int { while (flag()) { this.m = 1; } return 0; }",
        "function helper(): int { for (int i in [1]) { this.m = i; } return 0; }",
        "function helper(): int { return this.other(); } function other(): int { return 1; }",
        "function helper(): int { return this.k; } int k { get => 1; set(int x) { this.ok = false; } }",
    ] {
        assert!(rejected(&calling(members)), "{members}");
    }
}

#[test]
fn a_field_the_called_code_sets_on_every_path_counts() {
    for members in [
        "function helper(): int { this.m = 1; return 0; }",
        "function helper(): int { if (flag()) { this.m = 1; } else { this.m = 2; } return 0; }",
        "function helper(): int { if (flag()) { this.m = 1; return 1; } this.m = 2; return 0; }",
        "function helper(): int { while (true) { this.m = 1; return 0; } }",
        "function helper(): int { while (true) { this.m = 1; if (flag()) { break; } } return this.set(); } function set(): int { this.m = 2; return 0; }",
        "function helper(): int { try { return 0; } finally { this.m = 1; } }",
        "function helper(): int { return this.other(); } function other(): int { this.m = 1; return 1; }",
        "function helper(): int { return this.k; } int k { get => this.other(); } function other(): int { this.m = 1; return 1; }",
        // A call that comes back only through itself sets nothing for certain, and cannot be judged.
        "function helper(): int { if (flag()) { this.m = 1; return 0; } return this.helper(); }",
    ] {
        assert!(!rejected(&calling(members)), "{members}");
    }
}

/// Nobody can follow these: any `mutable` field may be set.
#[test]
fn code_that_cannot_be_followed_counts_every_mutable_field() {
    for members in [
        "function helper(): int { return take(this); }",
        "open function helper(): int { return 0; }",
        "function helper(): int { return 0; } function helper(int n): int { return n; }",
        "function helper(): int { var f = function(): int => this.set(); return f(); } function set(): int { this.m = 2; return 0; }",
    ] {
        let src = calling(members).replace("class C extends B", "open class C extends B");
        assert!(!rejected(&src), "{members}");
    }
}
