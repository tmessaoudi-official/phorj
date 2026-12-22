//! An integer keeps the base and the separators it was written with: `phg format` once turned the file
//! mode `0o600` into `384` (DEC-763).

use super::tests::{assert_idempotent, fmt};

#[test]
fn an_integer_keeps_its_written_base() {
    let src = "package Main;\nfunction f(int n): int {\n    int a = 0o600;\n    int b = 0xFF + 1_000;\n    int c = -0b101;\n    string s = \"{0o17} {a}\";\n    return match (n) {\n        0x10 => 0o7,\n        default => 12\n    };\n}\n";
    let out = fmt(src);
    for want in [
        "a = 0o600;",
        "b = 0xFF + 1_000;",
        "c = -0b101;",
        "0x10 => 0o7,",
        "default => 12",
    ] {
        assert!(out.contains(want), "lost `{want}`:\n{out}");
    }
    assert_idempotent(src);
}
