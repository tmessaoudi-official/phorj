use super::support::*;

/// DEC-887: `throw e` of a caught `Error` throws what its `try` can throw, each named when missing.
#[test]
fn a_caught_error_thrown_on_throws_what_the_try_throws() {
    let check = |body: &str| {
        let src = format!(
            "class AError implements Error {{ constructor(public string message) {{}} }}
class BError implements Error {{ constructor(public string message) {{}} }}
function f() -> int throws AError | BError {{ throw new AError(\"a\"); }}
{body}
function main() -> void {{}}"
        );
        errors_of(&src)
            .into_iter()
            .map(|d| d.message)
            .collect::<Vec<_>>()
    };
    let undeclared = |t: &str| format!("`{t}` is thrown here but neither caught nor declared");
    for (body, want) in [
        ("throws AError | BError { try { return f(); } catch (Error e) { throw e; } }", vec![]),
        ("throws AError { try { return f(); } catch (Error e) { throw e; } }", vec!["BError"]),
        ("{ try { return f(); } catch (Error e) { throw e; } }", vec!["AError", "BError"]),
        ("{ try { return f(); } catch (AError e) { return 1; } catch (Error e) { throw e; } }", vec!["BError"]),
        ("{ try { return 1; } catch (Error e) { throw e; } }", vec![]),
        // A copy, a parameter and an error caught by an inner `try` say nothing of what they hold.
        ("throws AError | BError { try { return f(); } catch (Error e) { Error d = e; throw d; } }", vec!["Error"]),
        ("{ try { try { return f(); } catch (AError | BError x) { return 2; } } catch (Error e) { throw e; } }", vec![]),
    ] {
        let want: Vec<String> = want.into_iter().map(undeclared).collect();
        assert_eq!(check(&format!("function g() -> int {body}")), want, "{body}");
    }
    let held = "function g(Error e) -> int { throw e; }";
    assert_eq!(check(held), [undeclared("Error")]);
    let lambda = "function g() -> int throws AError | BError { try { return f()?; } catch (Error e) { () => int k = function(): int { throw e; }; return k(); } }";
    assert_eq!(check(lambda), [undeclared("AError"), undeclared("BError")]);
}

/// The variable of `catch (A | B e)` is a union of errors: `throw e` throws each of them.
#[test]
fn a_union_of_errors_is_thrown_on() {
    let check = |throws: &str| {
        let src = format!(
            "class AError implements Error {{ constructor(public string message) {{}} }} \
             class BError implements Error {{ constructor(public string message) {{}} }} \
             function f(int n) -> int throws AError, BError {{ if (n > 0) {{ throw new AError(\"a\"); }} throw new BError(\"b\"); }} \
             function g() -> int throws {throws} {{ try {{ return f(1); }} catch (AError | BError e) {{ throw e; }} }} \
             function main() -> void {{}}"
        );
        errors_of(&src)
    };
    assert_eq!(check("AError, BError"), []);
    let only_a = check("AError");
    assert_eq!(only_a.len(), 1, "{only_a:?}");
    assert_eq!(only_a[0].code, Some("E-THROW-UNDECLARED"));
    assert!(only_a[0].message.contains("`BError`"), "{only_a:?}");
}
