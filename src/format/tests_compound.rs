//! A compound assignment formats as written, not as its desugar (DEC-643): `phg format` once
//! rewrote `x += 1` to `x = x + 1`, and the guide example lost every compound form that way.

use super::tests::{assert_idempotent, fmt};

#[test]
fn a_compound_assignment_formats_as_written() {
    let src = "package Main;\nfunction f(): void {\n    mutable List<int> a = [1];\n    a[k()] += 5;\n    a[0] *= 2 + 3;\n    a[k()]++;\n    a[0]--;\n    mutable int? o = null;\n    o ??= 7;\n    for (mutable int i = 0; i < 3; i++) {\n        a[0] -= i;\n    }\n    a[0] = a[0] + 1;\n}\n";
    let out = fmt(src);
    for want in [
        "a[k()] += 5;",
        "a[0] *= 2 + 3;",
        "a[k()]++;",
        "a[0]--;",
        "o ??= 7;",
        "i < 3; i++)",
        "a[0] -= i;",
        "a[0] = a[0] + 1;",
    ] {
        assert!(out.contains(want), "lost `{want}`:\n{out}");
    }
    assert_idempotent(src);
}
