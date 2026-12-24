//! What a lifted `catch` takes, against what PHP's clause takes.

use super::super::exceptions::tests::check;
use crate::lift::lifter::lift_source;

fn lift(body: &str) -> String {
    lift_source(&format!("<?php\n{body}\n")).unwrap_or_else(|e| panic!("{e}\n{body}"))
}

/// The head of the clause that lifts `catch (<php> $e)`, in a program that also holds `more`.
fn clause(php: &str, more: &str) -> String {
    let out = lift(&format!(
        "{more}\nfunction f(): string {{ try {{ return 'a'; }} catch ({php} $e) {{ return $e->getMessage(); }} }}"
    ));
    check(&out).unwrap_or_else(|e| panic!("{e}\n{out}"));
    let from = out.find("}\n    catch (").expect("a clause") + "}\n    catch (".len();
    out[from..from + out[from..].find(')').expect("its end")].to_string()
}

#[test]
fn a_parent_class_lifts_to_the_union_it_covers() {
    for (php, want) in [
        ("\\Exception", "Error e"),
        ("\\Throwable", "Error e"),
        (
            "\\runtimeexception",
            "RuntimeError | InvalidValueError | MathError e",
        ),
        ("\\LogicException", "LogicError | InvalidValueError e"),
        (
            "\\Error",
            "RuntimeError | InvalidValueError | MathError | TypeMismatchError e",
        ),
        ("\\ArithmeticError", "MathError e"),
        ("\\InvalidArgumentException", "InvalidValueError e"),
        (
            "\\TypeError | \\LogicException",
            "TypeMismatchError | LogicError | InvalidValueError e",
        ),
        ("\\TypeError | \\Exception", "Error e"),
    ] {
        assert_eq!(clause(php, ""), want, "{php}");
    }
}

/// A type only an exception PHP does not catch there leads to is left out of the union.
#[test]
fn a_union_leaves_out_what_php_would_not_catch() {
    let thrown = "function g(): void { throw new \\InvalidArgumentException('x'); }";
    assert_eq!(
        clause("\\RuntimeException", thrown),
        "RuntimeError | MathError e"
    );
    assert_eq!(
        clause("\\LogicException", thrown),
        "LogicError | InvalidValueError e"
    );
    // Both lead there: the type stays, and the note says what that means.
    let both = "function g(int $n): void { if ($n > 0) { throw new \\InvalidArgumentException('x'); } throw new \\OutOfBoundsException('y'); }";
    assert_eq!(
        clause("\\RuntimeException", both),
        "RuntimeError | InvalidValueError | MathError e"
    );
}

fn notes(out: &str) -> Vec<&str> {
    out.lines()
        .take_while(|l| l.starts_with("//"))
        .filter(|l| l.contains("CANNOT LIFT"))
        .collect()
}

fn try_with(clauses: &[&str], more: &str) -> String {
    let clauses: String = clauses
        .iter()
        .map(|c| format!(" catch ({c} $e) {{ return '1'; }}"))
        .collect();
    lift(&format!(
        "{more}\nfunction f(): string {{ try {{ return 'a'; }}{clauses} }}"
    ))
}

#[test]
fn clauses_that_become_one_type_are_noted() {
    let out = try_with(&["\\InvalidArgumentException", "\\OutOfRangeException"], "");
    assert_eq!(
        notes(&out),
        ["// CANNOT LIFT: a thrown `OutOfRangeException` reaches `catch (OutOfRangeException)` in PHP and \
          `catch (InvalidArgumentException)` in this draft, where it is caught as `InvalidValueError`. \
          Give it an error class of its own, or merge the clauses."]
    );
    // The first clause takes what PHP gives the second, or what PHP gives no clause at all.
    let app = "class AppException extends \\Exception {}";
    let out = try_with(&["\\RuntimeException", "\\Exception"], app);
    assert!(
        notes(&out).len() == 1
            && out.contains("a thrown `AppException` reaches `catch (Exception)` in PHP and `catch (RuntimeException)` in this draft"),
        "{out}"
    );
    let out = try_with(&["\\RuntimeException"], app);
    assert!(out.contains("reaches no `catch` in PHP and"), "{out}");
}

#[test]
fn a_clause_for_a_fault_of_the_engine_is_noted() {
    for class in [
        "DivisionByZeroError",
        "TypeError",
        "ValueError",
        "Error",
        "Throwable",
    ] {
        let out = try_with(&[class], "");
        assert!(
            notes(&out).len() == 1
                && notes(&out)[0].contains(&format!(
                    "`catch ({class})` also takes the faults PHP raises"
                )),
            "{class}: {out}"
        );
    }
}

#[test]
fn clauses_that_agree_carry_no_note() {
    let app = "class BaseException extends \\RuntimeException {}\n\
               final class NotFoundException extends BaseException {}\n\
               class Plain {}\n\
               function g(int $n): void { if ($n > 0) { throw new NotFoundException('x'); } throw new \\InvalidArgumentException('y'); }";
    for clauses in [
        &[
            "NotFoundException",
            "BaseException",
            "\\RuntimeException",
            "\\Exception",
        ][..],
        &["\\InvalidArgumentException", "\\RuntimeException"],
        &["\\LogicException", "\\RuntimeException", "\\Exception"],
        &["\\Exception"],
        &["Vendor\\Thing", "\\Exception"],
    ] {
        let out = try_with(clauses, app);
        let of_a_try: Vec<_> = notes(&out)
            .into_iter()
            .filter(|n| !n.contains("Vendor"))
            .collect();
        assert!(of_a_try.is_empty(), "{clauses:?}: {out}");
    }
}

/// A caught `Exception` thrown on stands for what the `try` can throw (DEC-887). Its callers are covered.
#[test]
fn an_error_thrown_on_declares_what_the_try_throws() {
    let out = lift(
        "function g(int $n): int { if ($n > 0) { throw new \\LogicException('x'); } return $n; }\n\
         function h(int $n): int { try { return g($n); } catch (\\Exception $e) { echo 'log'; throw $e; } }\n\
         function k(int $n): int { try { return h($n); } catch (\\Exception $e) { return -1; } }",
    );
    assert!(
        out.contains("function h(int n): int throws LogicError {"),
        "{out}"
    );
    assert!(!out.contains("CANNOT LIFT"), "{out}");
    assert!(out.contains("function k(int n): int {"), "{out}");
}

/// An exception made in one place and thrown in another is imported like a thrown one.
#[test]
fn an_exception_only_made_is_imported() {
    let out = lift("function g(): \\RuntimeException { return new \\RuntimeException('x'); }");
    assert!(
        out.contains("import Core.ErrorModule.RuntimeError;"),
        "{out}"
    );
}

/// What a method of another object throws is not known: the note says so, beside the types that are.
#[test]
fn an_error_thrown_on_after_an_unknown_call_carries_a_note() {
    let note = "// CANNOT LIFT: `store` throws a caught `Error` on";
    let store = |body: &str| {
        lift(&format!(
            "class Repo {{ public function save(int $n): int {{ return $n; }} }}\n\
             function g(int $n): int {{ if ($n > 0) {{ throw new \\LogicException('x'); }} return $n; }}\n\
             function store(Repo $r, int $n): int {{ try {{ {body} }} catch (\\Exception $e) {{ throw $e; }} }}"
        ))
    };
    let alone = store("return $r->save($n);");
    assert!(alone.contains(note), "{alone}");
    assert!(alone.contains("throws Error {"), "{alone}");
    let beside = store("return $r->save(g($n));");
    assert!(beside.contains(note), "{beside}");
    assert!(beside.contains("throws LogicError {"), "{beside}");
    let known = store("return g($n);");
    assert!(!known.contains("CANNOT LIFT"), "{known}");
}
