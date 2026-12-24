//! `throw e` of a caught `Error` throws what its `try` can throw (DEC-887).

use super::{agrees, program};

const ERRORS: &str = "\
class AError implements Error { constructor(public string message) {} }
class BError implements Error { constructor(public string message) {} }
function f(int n): int throws AError | BError {
  if (n == 1) { throw new AError(\"a\"); }
  if (n == 2) { throw new BError(\"b\"); }
  return n;
}
";

/// `function g(int n): int throws A, B { body }`, called with 1, 2 and 3, and what each call gives.
fn check(throws: &str, body: &str, want: &str) {
    let types = format!("{ERRORS}function g(int n): int{throws} {{ {body} }}\n");
    let arm = |e: &str| match throws.contains(e) {
        true => format!(" catch ({e} e) {{ Output.printLine(\"{e} \" + e.message); }}"),
        false => String::new(),
    };
    let arms = arm("AError") + &arm("BError");
    let call = "Output.printLine(\"{g(i)}\");";
    let call = match arms.is_empty() {
        true => call.to_string(),
        false => format!("try {{ {call} }}{arms}"),
    };
    agrees(
        &program(&[], &types, &format!("for (int i in 1..=3) {{ {call} }}")),
        want,
    );
}

/// Declared by the function, narrowed by the clauses before it, or caught again.
#[test]
fn a_caught_error_thrown_on_reaches_the_caller() {
    check(
        " throws AError | BError",
        "try { return f(n); } catch (Error e) { Output.printLine(\"log\"); throw e; }",
        "log\nAError a\nlog\nBError b\n3\n",
    );
    check(
        " throws BError",
        "try { return f(n); } catch (AError e) { return 7; } catch (Error e) { throw e; }",
        "7\nBError b\n3\n",
    );
    check(
        "",
        "try { return f(n); } catch (Error e) { try { throw e; } catch (AError a) { return 10; } catch (BError b) { return 20; } }",
        "10\n20\n3\n",
    );
    check(
        " throws AError",
        "try { try { return f(n); } catch (Error e) { throw e; } } catch (BError e) { return 9; }",
        "AError a\n9\n3\n",
    );
    check(
        " throws AError | BError",
        "try { return f(n)?; } catch (Error e) { () => int throws AError | BError k = function(): int throws AError | BError { throw e; }; return k()?; }",
        "AError a\nBError b\n3\n",
    );
}
