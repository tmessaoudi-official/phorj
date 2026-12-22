//! `Core.DebugModule` (DEC-238) end-to-end fixture: dump's pass-through + capture + printing, dd's
//! dump-and-exit, and `Runtime.exit`'s clean-termination semantics — on BOTH backends, including
//! the exit CODE via the Batch-1-B channel (`cmd_treewalk_exit` / `cmd_run_exit`). The rendering
//! format itself is pinned by the `src/ext/debug/natives.rs` unit tests AND, across all THREE backends,
//! by `conformance/lang/dump.phg` (the PHP twin `__phorj_debug_render` renders byte-identically).

use phorj::cli::{cmd_run, cmd_run_exit, cmd_transpile, cmd_treewalk, cmd_treewalk_exit};

fn both(src: &str, expected: &str) {
    let tree = cmd_treewalk(src).expect("program runs on the interpreter");
    assert_eq!(tree, expected, "interpreter output");
    assert_eq!(
        cmd_run(src).expect("program runs on the VM"),
        tree,
        "interp ≡ VM"
    );
}

fn both_exit(src: &str, expected_out: &str, expected_code: i64) {
    let (out, code) = cmd_treewalk_exit(src).expect("interpreter runs");
    assert_eq!(
        (out.as_str(), code),
        (expected_out, expected_code),
        "interpreter"
    );
    let (out, code) = cmd_run_exit(src).expect("VM runs");
    assert_eq!((out.as_str(), code), (expected_out, expected_code), "VM");
}

#[test]
fn dump_prints_passes_through_and_captures() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.String;
import Core.DebugModule;
import Core.DebugModule.Debug;
class User { constructor(public string name, public int age) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  int doubled = Debug.dump(21).value() * 2;
  Output.printLine("doubled {doubled}");
  string snap = Debug.dump(new User("Ada", 36)).text();
  bool hasClass = String.contains(snap, "User \{");
  Output.printLine("snap-has-class {hasClass}");
  discard Debug.dump(["k" => [1, 2]]);
}
"#;
    both(
        src,
        "21\ndoubled 42\nUser { age: 36, name: \"Ada\" }\nsnap-has-class true\n{ \"k\" => [1, 2] }\n",
    );
}

#[test]
fn runtime_exit_is_clean_and_carries_the_code() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Runtime;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("before");
  Runtime.exit(3);
  Output.printLine("unreachable");
}
"#;
    both_exit(src, "before\n", 3);
}

#[test]
fn dd_dumps_then_exits_one() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.DebugModule;
import Core.DebugModule.Debug;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("checking");
  Debug.dd([1, 2]);
  Output.printLine("unreachable");
}
"#;
    both_exit(src, "checking\n[1, 2]\n", 1);
}

/// exit(0) is a NORMAL success termination — distinguishable from a fault in every harness.
#[test]
fn exit_zero_is_success() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Runtime;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("done early");
  Runtime.exit(0);
}
"#;
    both_exit(src, "done early\n", 0);
}

/// The gate is LIFTED: `Core.DebugModule` transpiles, emitting the `__phorj_debug_render` twin (+ the
/// enum table). The three-backend BYTE-IDENTITY of the format is pinned by
/// `conformance/lang/dump.phg` (interpreter + VM + real PHP against one golden).
#[test]
fn debug_transpiles_with_the_twin_renderer() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.DebugModule;
import Core.DebugModule.Debug;
#[Entry(kind: EntryKind.Cli)] function main(): void { discard Debug.dump([1, 2]); }
"#;
    let php = cmd_transpile(src).expect("Core.DebugModule transpiles now");
    assert!(php.contains("__phorj_debug_render"), "twin missing:\n{php}");
    assert!(
        php.contains("__phorj_debug_enums"),
        "enum table missing:\n{php}"
    );
}

/// PHP's `Exception` adds its own state to a class that implements `Error`: the trace, holding the
/// arguments of every pending call, the file and the line. Neither a dump nor `==` sees it.
#[test]
fn an_error_object_shows_and_compares_its_own_fields_on_every_leg() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.DebugModule.Debug;
class PlainError implements Error { constructor(public string message) {} }
class CodeError implements Error { constructor(public string message, public int code, public string file) {} }
class GuardedError implements Error { constructor(public string message, protected int code) {} }
open class BaseError implements Error { constructor(public string message, public Error? cause) {} }
class SubError extends BaseError { private string trace = "t"; private string previous = "p"; }
open class Count { public int from = 1; constructor(public int n) {} }
class Step extends Count { public int by = 2; constructor(int n) { parent.constructor(n); } }
function make(string password): Error { return new PlainError("no"); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  discard Debug.dump(make("s3cret"));
  discard Debug.dump(new CodeError("c", 4, "f"));
  discard Debug.dump(new GuardedError("g", 5));
  discard Debug.dump(new SubError("s", null));
  Error first = make("a");
  Error second = make("b");
  Error third = new PlainError("other");
  Output.printLine("{first == second} {first == third}");
  Output.printLine("{new GuardedError(\"g\", 5) == new GuardedError(\"g\", 6)}");
  discard Debug.dump(new Step(3));
}
"#;
    let want = "PlainError { message: \"no\" }
CodeError { code: 4, file: \"f\", message: \"c\" }
GuardedError { code: 5, message: \"g\" }
SubError {
    cause: null
    message: \"s\"
    previous: \"p\"
    trace: \"t\"
}
true false
false
Step { by: 2, from: 1, n: 3 }
";
    both(src, want);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let code = cmd_transpile(src).expect("transpiles");
    let args = ["-n", "-d", "display_errors=1", "-r"];
    let code = code.trim_start_matches("<?php").to_string();
    match std::process::Command::new(&php)
        .args(args)
        .arg(&code)
        .output()
    {
        Ok(o) => assert_eq!(String::from_utf8_lossy(&o.stdout), want, "{o:?}\n{code}"),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found: {e}"
        ),
    }
}
