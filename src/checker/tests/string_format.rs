//! W3-5 / DEC-199 slice 1 — `String.format` = PHP-style `%` sprintf (`%s`/`%d`/`%%`), strict.
//!
//! `String.format` is a real native (`text_format` / `__phorj_format`); the checker special-cases it
//! for arg-type validation + a compile-time `E-FORMAT-UNSUPPORTED`/`E-FORMAT-ARG-COUNT` gate on a
//! LITERAL spec. These tests go through `check_and_expand` (where the special-case + DEC-197 bare-import
//! rewrite run). `%d`-type strictness is a RUNTIME fault (not a compile error), so those cases type OK.
use super::support::*;

fn expand(src: &str) -> Result<crate::ast::Program, String> {
    crate::cli::check_and_expand(&prog_raw(src), src)
}

#[test]
fn qualified_format_resolves() {
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%s owes %d\", [\"Ada\", 3]); }"
        )
        .is_ok(),
        "qualified String.format should type-check"
    );
}

#[test]
fn bare_imported_format_resolves() {
    // DEC-197 bare import + the bare→qualified rewrite.
    assert!(
        expand(
            "package Main; import Core.String.format; \
             function main(): void { var s = format(\"%s = %d\", [\"n\", 7]); }"
        )
        .is_ok(),
        "a bare member-imported format should resolve"
    );
}

#[test]
fn heterogeneous_value_list_is_accepted() {
    // Format values are positional scalars — a mixed literal list is fine (it would otherwise fail the
    // homogeneous list-literal rule), and an empty list matches a no-directive spec.
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var a = String.format(\"%s %d %d\", [\"x\", 1, 2]); \
                                     var b = String.format(\"plain\", new List<string>()); }"
        )
        .is_ok(),
        "a heterogeneous / empty value list should type-check"
    );
}

#[test]
fn percent_percent_is_a_literal_not_a_directive() {
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%d%%\", [50]); }"
        )
        .is_ok(),
        "%% is a literal percent, not a directive (one value for the one %d)"
    );
}

#[test]
fn unsupported_directive_is_rejected_for_a_literal_spec() {
    // `%c` (char) is not supported — the supported set is `%s`/`%d`/`%f`/`%e`/`%E`/`%g`/`%G`/`%x`/`%X`/
    // `%o`/`%b`/`%%`.
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%c\", [65]); }",
    )
    .expect_err("%c is not supported");
    assert!(err.contains("E-FORMAT-UNSUPPORTED"), "got:\n{err}");
}

#[test]
fn slice3c_shortest_repr_conversions_are_accepted() {
    // `%g`/`%G` (slice 3c) type-check on a literal spec, including a `.precision` (significant digits).
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%g %G %.3g %+g\", [1.5, 1.5, 1.5, 1.5]); }"
        )
        .is_ok(),
        "shortest-repr conversions should type-check"
    );
}

#[test]
fn slice3b_scientific_conversions_are_accepted() {
    // `%e`/`%E` (slice 3b) type-check on a literal spec (runtime enforces number-or-fault), including
    // a `.precision` (float conversions take one).
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%e %E %.2e %+e\", [1.5, 1.5, 1.5, 1.5]); }"
        )
        .is_ok(),
        "scientific conversions should type-check"
    );
}

#[test]
fn scientific_operand_type_defers_to_runtime_like_f() {
    // `%e` matches `%f`'s compile-time baseline exactly: the checker validates the `(string, list)`
    // shape + directive count, NOT per-operand types — a wrong-type operand faults identically at
    // RUNTIME on both backends (byte-identical), never at compile time. Pin the parity so a future
    // change can't tighten one without the other.
    let ok_e = "package Main; import Core.String; \
                function main(): void { var s = String.format(\"%e\", [\"hi\"]); }";
    let ok_f = "package Main; import Core.String; \
                function main(): void { var s = String.format(\"%f\", [\"hi\"]); }";
    assert!(
        expand(ok_e).is_ok(),
        "%e defers operand-type to runtime, like %f"
    );
    assert!(
        expand(ok_f).is_ok(),
        "%f defers operand-type to runtime (control)"
    );
}

#[test]
fn slice3_integer_radix_conversions_are_accepted() {
    // `%x`/`%X`/`%o`/`%b` (slice 3a) type-check on a literal spec (runtime enforces int-or-fault).
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%x %X %o %b\", [255, 255, 8, 5]); }"
        )
        .is_ok(),
        "integer-radix conversions should type-check"
    );
}

#[test]
fn slice3_precision_on_radix_is_unsupported() {
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%.4x\", [255]); }",
    )
    .expect_err("precision on %x is not supported this slice");
    assert!(err.contains("E-FORMAT-UNSUPPORTED"), "got:\n{err}");
}

#[test]
fn arg_count_mismatch_is_rejected_for_a_literal_spec() {
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%s %s\", [\"only-one\"]); }",
    )
    .expect_err("2 directives but 1 value must be rejected");
    assert!(err.contains("E-FORMAT-ARG-COUNT"), "got:\n{err}");
}

#[test]
fn non_list_values_arg_is_rejected() {
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%d\", 5); }",
    )
    .expect_err("the values argument must be a list");
    assert!(err.contains("E-FORMAT-ARGS-TYPE"), "got:\n{err}");
}

#[test]
fn slice2_flags_width_precision_type_check() {
    // Flags (`-`/`0`/`+`), width, and `%f` precision are accepted (slice 2).
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%-5d %08.2f %+d %.3f\", [1, 2.5, 3, 4.0]); }"
        )
        .is_ok(),
        "flags/width/%f-precision should type-check"
    );
}

#[test]
fn slice4a_precision_on_string_is_accepted() {
    // Precision on `%s` (slice 4a) truncates to N chars — type-checks on a literal spec.
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%.2s %6.3s\", [\"abcd\", \"hello\"]); }"
        )
        .is_ok(),
        "precision on %s should type-check"
    );
}

#[test]
fn slice4b_positional_args_accepted_reorder_and_reuse() {
    // `%N$` positional (slice 4b): reorder + reuse type-check against a literal list.
    assert!(
        expand(
            "package Main; import Core.String; \
             function main(): void { var s = String.format(\"%2$s %1$s %1$s\", [\"a\", \"b\"]); }"
        )
        .is_ok(),
        "positional reorder/reuse should type-check"
    );
}

#[test]
fn slice4b_mixing_positional_and_sequential_is_rejected() {
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%s %1$s\", [\"a\"]); }",
    )
    .expect_err("mixing positional and sequential must be rejected");
    assert!(err.contains("E-FORMAT-MIXED-POSITIONAL"), "got:\n{err}");
}

#[test]
fn slice4b_unreferenced_value_is_rejected() {
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%1$s\", [\"a\", \"b\"]); }",
    )
    .expect_err("an unreferenced value must be rejected");
    assert!(err.contains("E-FORMAT-ARG-COUNT"), "got:\n{err}");
}

#[test]
fn slice4b_out_of_range_index_is_rejected() {
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%3$s\", [\"a\", \"b\"]); }",
    )
    .expect_err("an out-of-range positional index must be rejected");
    assert!(err.contains("E-FORMAT-ARG-COUNT"), "got:\n{err}");
}

#[test]
fn precision_on_int_is_unsupported() {
    // Precision on `%d` is DELIBERATELY rejected (developer-ruled, Invariant 15): PHP silently ignores
    // it, which is exactly the surprise Phorj's strict renderer removes — a literal spec is E-FORMAT-UNSUPPORTED.
    let err = expand(
        "package Main; import Core.String; \
         function main(): void { var s = String.format(\"%.3d\", [42]); }",
    )
    .expect_err("precision on %d is deliberately unsupported");
    assert!(err.contains("E-FORMAT-UNSUPPORTED"), "got:\n{err}");
}

#[test]
fn dynamic_runtime_spec_type_checks() {
    // A runtime (non-literal) spec skips the compile-time directive gate (validated at runtime); it
    // must still type-check as a `string` argument.
    assert!(
        expand(
            "package Main; import Core.String; \
             function fmt(string tmpl): string { return String.format(tmpl, [1, 2]); }"
        )
        .is_ok(),
        "a dynamic runtime spec should type-check (validated at runtime)"
    );
}

#[test]
fn a_literal_float_precision_above_53_is_refused() {
    // DEC-787: PHP cuts it to 53 with a Notice, so a literal spec is refused at check time.
    let prog = |spec: &str| {
        expand(&format!(
            "package Main; import Core.String; \
             function main(): void {{ var s = String.format(\"{spec}\", [1.5]); }}"
        ))
    };
    for conv in ["f", "e", "E", "g", "G"] {
        assert!(prog(&format!("%.53{conv}")).is_ok(), "%.53{conv}");
        let err = prog(&format!("%.54{conv}")).expect_err("a precision of 54");
        assert!(
            err.contains("E-FORMAT-UNSUPPORTED") && err.contains("at most 53"),
            "got:\n{err}"
        );
    }
    assert!(prog("%.99s").is_ok(), "`%s` truncates to a length");
}
