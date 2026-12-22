//! LIFT-COMPOUND-TARGET-TWICE (DEC-643): PHP evaluates the place of `$a[k()] += v` once. The lifter
//! wrote the desugar `a[k()] = a[k()] + v`, so the draft called `k` twice. It now writes the compound
//! form, which phorj evaluates once (`ast::lower_compound`), and refuses a compound PHP operator that
//! phorj has no compound form for when its place runs code.

use super::lifter::lift_source;

fn lifted(src: &str) -> String {
    lift_source(src).unwrap_or_else(|e| panic!("expected a lift, refused: {e}\n{src}"))
}

/// The lifted draft run on the VM and the tree-walker: both print `want`.
fn runs_to(out: &str, want: &str) {
    let vm = crate::cli::cmd_run_exit(out).unwrap_or_else(|e| panic!("vm: {}\n{out}", e.message));
    assert_eq!(vm, (want.to_string(), 0), "vm\n{out}");
    let tw = crate::cli::cmd_treewalk_exit(out)
        .unwrap_or_else(|e| panic!("tree-walker: {}\n{out}", e.message));
    assert_eq!(tw, (want.to_string(), 0), "tree-walker\n{out}");
}

const K: &str =
    "<?php\nfunction k(): int {\n    echo \"k\\n\";\n    return 0;\n}\n$a = [10, 20];\n";

#[test]
fn a_compound_assignment_runs_its_place_once() {
    let out = lifted(&format!("{K}$a[k()] += 5;\necho $a[0], \"\\n\";\n"));
    assert!(out.contains("a[k()] += 5;"), "{out}");
    runs_to(&out, "k\n15\n");
}

#[test]
fn an_increment_runs_its_place_once() {
    let out = lifted(&format!("{K}$a[k()]++;\necho $a[0], \"\\n\";\n"));
    runs_to(&out, "k\n11\n");
}

#[test]
fn a_compound_operator_with_no_phorj_form_on_a_calling_place_is_refused() {
    let e = lift_source(&format!("{K}$a[k()] /= 2;\n")).expect_err("`/=` is float division");
    assert!(e.contains("twice"), "{e}");
}

#[test]
fn a_compound_assignment_on_a_plain_place_keeps_its_draft() {
    let out = lifted(&format!(
        "{K}$a[1] -= 5;\n$n = 1;\n$n *= 3;\necho $a[1], $n, \"\\n\";\n"
    ));
    runs_to(&out, "153\n");
}

/// The sibling found sweeping the class: `$a[k()][] = v` lifted to `a[k()] = List.append(a[k()], v)`,
/// calling `k` twice. An append has no compound form, so a calling place is refused.
#[test]
fn an_append_to_a_calling_place_is_refused() {
    let e = lift_source(&format!("{K}$a[k()][] = 5;\n")).expect_err("the place calls k");
    assert!(e.contains("twice"), "{e}");
    let out = lifted("<?php\n$a = [[1]];\n$a[0][] = 5;\necho count($a[0]), \"\\n\";\n");
    assert!(out.contains("List.append"), "{out}");
}
