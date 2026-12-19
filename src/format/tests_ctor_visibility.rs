//! FORMAT-DROPS-CTOR-VISIBILITY: `phg format` printed every constructor without its own modifier, so a
//! `private constructor` became public (it damaged `examples/guide/ctor-visibility.phg`), and an
//! own-line comment above a class member moved into the next method's body.

use super::tests::{assert_idempotent, fmt};

#[test]
fn a_constructor_keeps_its_visibility() {
    for (src, want) in [
        (
            "package Main;\nclass C {\n    private constructor(private int n) {}\n}\n",
            "    private constructor(private int n) {}",
        ),
        (
            "package Main;\nclass C {\n    protected constructor(int n) {\n        int m = n;\n    }\n}\n",
            "    protected constructor(int n) {",
        ),
        (
            "package Main;\ntrait T {\n    private constructor(public int b) {}\n}\n",
            "    private constructor(public int b) {}",
        ),
        (
            "package Main;\ndeclare class D {\n    private constructor(int n);\n}\n",
            "    private constructor(int n);",
        ),
    ] {
        let out = fmt(src);
        assert!(out.contains(want), "lost `{want}`:\n{out}");
        assert_idempotent(src);
    }
}

#[test]
fn a_comment_above_a_member_stays_above_it() {
    let src = "package Main;\nclass C {\n    // about the constructor\n    private constructor(private int n) {}\n    // about the method\n    function value(): int {\n        return this.n;\n    }\n}\n";
    let out = fmt(src);
    assert!(
        out.contains("    // about the constructor\n    private constructor"),
        "the constructor's comment moved:\n{out}"
    );
    assert!(
        out.contains("    // about the method\n    function value()"),
        "the method's comment moved:\n{out}"
    );
    assert_idempotent(src);
}
