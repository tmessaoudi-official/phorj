//! What a class that implements `Error` may hold (DEC-791 to DEC-794): in the generated PHP it
//! extends `Exception`, whose fields and final methods it must fit, and which PHP does not clone.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
";

fn program(types: &str, main: &str) -> String {
    format!("{HEAD}{types}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {main} }}\n")
}

/// `want` on both engines and under PHP. Returns the generated PHP.
fn prints(types: &str, main: &str, want: &str) -> String {
    let src = program(types, main);
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), want, "{types}");
    assert_eq!(cmd_run(&src).expect("VM"), want, "{types}");
    let code = cmd_transpile(&src).expect("transpiles");
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return code;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let args = ["-n", "-d", "display_errors=1", "-r"];
    let body = code.trim_start_matches("<?php").to_string();
    match Command::new(&php).args(args).arg(&body).output() {
        Ok(o) => assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            want,
            "PHP: {o:?}\n{body}"
        ),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found: {e}"
        ),
    }
    code
}

/// The codes `types` is refused with, in order.
fn codes(types: &str) -> Vec<String> {
    let Err(e) = cmd_check(&program(types, "")) else {
        return Vec::new();
    };
    assert!(!e.contains("__phorj"), "{e}");
    e.lines()
        .filter_map(|l| {
            Some(
                l.trim()
                    .strip_prefix('[')?
                    .strip_suffix(']')
                    .filter(|c| c.starts_with("E-"))?
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn a_field_of_exception_comes_from_anywhere() {
    // A trait's field and promoted parameter, also in a class that is no error.
    prints(
        "trait T { public mutable string message = \"t\"; }
         trait P { constructor(public string message, public int line) {} }
         class AError implements Error { use T; }
         class BError implements Error { use P; }
         class Plain { use T; }",
        "try { throw new AError(); } catch (AError e) { Output.printLine(e.message); }
         try { throw new BError(\"p\", 3); } catch (BError e) { Output.printLine(\"{e.message} {e.line}\"); }
         Output.printLine(new Plain().message);",
        "t\np 3\nt\n",
    );
    // A hook, the class's own and a trait's, read and written.
    prints(
        "class AError implements Error { constructor(private mutable string m) {}
           string message { get => \"<{this.m}>\"; set(string v) { this.m = v; } } }
         trait H { int code { get => 7; } string file { get => \"f\"; } }
         class BError implements Error { public string message = \"\"; use H; }",
        "try { throw new AError(\"a\"); } catch (AError e) { e.message = \"b\"; Output.printLine(e.message); }
         try { throw new BError(); } catch (BError e) { Output.printLine(\"{e.code} {e.file}\"); }",
        "<b>\n7 f\n",
    );
    // A write restriction the checker has already applied.
    prints(
        "class AError implements Error { constructor(public private(set) mutable string message,
           public private(set) mutable int line, public private(set) mutable int other) {}
           function set(): void { this.message = \"n\"; this.line = 5; this.other = 6; } }",
        "try { throw new AError(\"a\", 1, 2); } catch (AError e) { e.set(); Output.printLine(\"{e.message} {e.line} {e.other}\"); }",
        "n 5 6\n",
    );
}

#[test]
fn a_field_that_does_not_fit_exception_is_refused() {
    for member in [
        "constructor(public string message, public int file) {}",
        "constructor(public string message, public string line) {}",
        "constructor(private string message) {}",
        "private int code = 1;",
        "public static int code = 4;",
        "public static string file = \"\";",
        "int file { get => 1; }",
        "public string? file;",
    ] {
        let text = if member.contains(" message") {
            ""
        } else {
            "public string message = \"\";"
        };
        let own = format!("class AError implements Error {{ {member} {text} }}");
        assert_eq!(codes(&own), ["E-ERROR-FIELD"], "{own}");
        let through =
            format!("trait T {{ {member} }} class AError implements Error {{ use T; {text} }}");
        assert_eq!(codes(&through), ["E-ERROR-FIELD"], "{through}");
        let plain = format!("class A {{ {member} }}");
        assert!(codes(&plain).is_empty(), "{plain}: {:?}", codes(&plain));
    }
    // `previous` and `trace` are `Exception`'s own.
    prints(
        "class AError implements Error { public string message = \"\"; constructor(private int previous, public string trace) {}
           function p(): int { return this.previous; } }",
        "try { throw new AError(1, \"t\"); } catch (AError e) { Output.printLine(\"{e.p()} {e.trace}\"); }",
        "1 t\n",
    );
}

#[test]
fn an_error_class_has_error_classes_as_parents() {
    let plain = "open class Base {} ";
    for t in [
        "class AError extends Base implements Error { public string message = \"\"; }",
        "interface App extends Error {} class AError extends Base implements App { public string message = \"\"; }",
        "open class MError implements Error { public string message = \"\"; } class AError extends MError, Base {}",
    ] {
        assert_eq!(codes(&format!("{plain}{t}")), ["E-ERROR-PARENT"], "{t}");
    }
    let fits = "interface App extends Error {} open class MError implements App { public string message = \"\"; }
                class AError extends MError {} class BError extends MError implements Error {}";
    assert!(codes(fits).is_empty(), "{:?}", codes(fits));
}

#[test]
fn a_constructor_sets_the_error_fields_it_inherits() {
    let base = "open class BaseError implements Error { constructor(public string message, public int code) {} } ";
    for t in [
        "class SubError extends BaseError { constructor(public string message) {} }",
        "class SubError extends BaseError { constructor(string m) {} }",
        "trait T { constructor(public string message) {} } class SubError extends BaseError { use T; }",
        "open class MidError extends BaseError {} class SubError extends MidError { constructor(public string message) {} }",
    ] {
        let got = codes(&format!("{base}{t}"));
        assert!(
            !got.is_empty() && got.iter().all(|c| c == "E-FIELD-UNINITIALIZED"),
            "{t}: {got:?}"
        );
    }
    // A trait's field, whose class has no constructor that sets it.
    let t = "trait T { public mutable string message; } class AError implements Error { use T; constructor() {} }";
    assert_eq!(codes(t), ["E-FIELD-UNINITIALIZED"]);
    let t = "trait T { public mutable string message; } class AError implements Error { use T; }";
    assert_eq!(codes(t), ["E-FIELD-UNINITIALIZED"]);
    prints(
        "open class BaseError implements Error { constructor(public mutable string message, public mutable int code) {} }
         class CError extends BaseError { constructor(string m) { parent.constructor(m, 4); } }
         class DError extends BaseError { constructor(string m) { this.message = m; this.code = 5; } }
         class EError extends BaseError {}
         class FError extends BaseError { constructor(public mutable string message, public mutable int code) {} }
         open class GError implements Error { public string message = \"g\"; public int? code; }
         class HError extends GError { constructor() {} }
         trait T { public mutable string message; }
         class IError implements Error { use T; constructor() { this.message = \"i\"; } }",
        "Output.printLine(\"{new CError(\"c\").code} {new DError(\"d\").code} {new EError(\"e\", 6).code} {new FError(\"f\", 7).code}\");
         Output.printLine(\"{new HError().message} {new HError().code is null} {new IError().message}\");",
        "4 5 6 7\ng true i\n",
    );
}

#[test]
fn with_copies_an_error_object() {
    let php = prints(
        "open class AError implements Error { constructor(public string message, public int code, private int own) {}
           function mine(): int { return this.own; }
           function twice(): AError { return this with { own = this.own * 2 }; } }
         class BError extends AError { constructor(public string more) { parent.constructor(\"b\", 1, 8); } }
         class P { constructor(public int x) {} function up(): P { return this with { x = this.x + 1 }; } }",
        "var a = new AError(\"m\", 3, 4); var b = a with { code = 9 };
         Output.printLine(\"{a.message} {a.code} {b.message} {b.code} {b.mine()} {b.twice().mine()} {a.mine()}\");
         AError c = new BError(\"z\"); var d = c with { message = \"n\" };
         Output.printLine(\"{d.message} {d.code} {d.mine()} {d instanceof BError}\");
         try { throw b; } catch (AError e) { Output.printLine(\"{e.code}\"); }
         var p = new P(1) with { x = 2 }; Output.printLine(\"{p.x} {p.up().x}\");",
        "m 3 m 9 4 8 4\nn 1 8 true\n9\n2 3\n",
    );
    // An object that is no error keeps PHP's own clone.
    assert!(php.contains("clone(new P(1), ['x' => 2])"), "{php}");
}

#[test]
fn a_method_name_differs_by_more_than_case_over_the_whole_class() {
    let clash = ["E-CASE-ONLY-NAME-CLASH"];
    for t in [
        "open class P { open function get(): int { return 1; } } class Q extends P { function gEt(): int { return 2; } }",
        "open class P { static function get(): int { return 1; } } open class M extends P {} class Q extends M { function gEt(): int { return 2; } }",
        "interface I { function get(): int; } class Q implements I { function get(): int { return 1; } function gEt(): int { return 2; } }",
        "interface I { function get(): int; } interface J extends I { function gEt(): int; }",
        "trait T { private function get(): int { return 1; } } class Q { use T; function gEt(): int { return 2; } }",
        "trait T { function get(): int { return 1; } } trait U { function gEt(): int { return 2; } } class Q { use T; use U; }",
        "open class A { function get(): int { return 1; } } open class B { function gEt(): int { return 2; } } class Q extends A, B {}",
        "open class A { open function get(): int { return 1; } } class Q extends A { rename A.get as takeIt; function takeit(): int { return 3; } }",
        "class Q { function get(): int { return 1; } function gEt(): int { return 2; } }",
        "interface I { function get(): int; function gEt(): int; }",
        "trait T { function get(): int { return 1; } function gEt(): int { return 2; } } class Q { use T; }",
    ] {
        assert_eq!(codes(t), clash, "{t}");
    }
    assert_eq!(
        codes("class AError implements Error { public string message = \"\"; function getmessage(): string { return \"\"; } }"),
        ["E-FINAL-PARENT-METHOD"]
    );
    // A parent's private method, its own or its trait's, is not the subclass's.
    prints(
        "trait T { private function put(): int { return 5; } function p(): int { return this.put(); } }
         open class P { use T; private function get(): int { return 1; } function g(): int { return this.get(); } }
         class Q extends P { function gEt(): int { return 2; } function pUt(): int { return 6; } }",
        "var q = new Q(); Output.printLine(\"{q.g()} {q.gEt()} {q.p()} {q.pUt()}\");",
        "1 2 5 6\n",
    );
}

/// Every error has a text, so a value known only as an `Error` has it too: `Error` itself, an
/// interface below it, a union, a parameter; the text read is the object's own.
#[test]
fn a_value_known_only_as_an_error_has_a_message() {
    prints(
        "interface AppError extends Error {}
         class OneError implements AppError { constructor(public string message) {} }
         class TwoError implements Error { constructor(private int n) {} string message { get => \"two {this.n}\"; } }
         class SixError implements Error { public string message = \"six\"; }
         interface Coded { function code(): int; }
         class CodedError implements Error, Coded { constructor(public string message) {} function code(): int { return 4; } }
         function both(Error & Coded e): string { return e.message + \"{e.code()}\"; }
         function based(BaseError e): string { return e.message; }
         abstract class BaseError implements Error {}
         class SubError extends BaseError { public string message = \"sub\"; }
         function text(Error e): string { return \"[\" + e.message + \"]\"; }
         function fail(int n): void throws OneError | TwoError | SubError | SixError {
             if (n == 1) { throw new OneError(\"one\"); }
             if (n == 2) { throw new TwoError(2); }
             if (n == 3) { throw new SubError(); }
             throw new SixError();
         }",
        "for (int n in 1..=4) { try { fail(n); } catch (Error e) { Output.printLine(text(e) + e.message); } }
         try { throw new OneError(\"u\"); } catch (OneError | SixError e) { Output.printLine(e.message + \"!\"); }
         AppError a = new OneError(\"i\"); Error? none = null;
         Output.printLine(\"{a.message} {none?.message ?? \"-\"} {both(new CodedError(\"c\"))} {based(new SubError())}\");",
        "[one]one\n[two 2]two 2\n[sub]sub\n[six]six\nu!\ni - c4 sub\n",
    );
    // No class of this program is an error.
    prints(
        "function text(Error e): string { return e.message; }",
        "Output.printLine(\"ok\");",
        "ok\n",
    );
}

#[test]
fn an_error_class_without_a_public_string_message_is_refused() {
    for t in [
        "class AError implements Error {}",
        "class AError implements Error { function message(): string { return \"\"; } }",
        "class AError implements Error { constructor(public int message) {} }",
        "class AError implements Error { constructor(protected string message) {} }",
        "class AError implements Error { constructor(string message) {} }",
        "interface App extends Error {} class AError implements App {}",
        "class AError implements Error { private mutable string m = \"\"; string message { set(string v) { this.m = v; } } }",
        "abstract class BaseError implements Error {} class AError extends BaseError {}",
    ] {
        assert_eq!(codes(t), ["E-ERROR-MESSAGE"], "{t}");
    }
}

#[test]
fn an_error_nobody_caught_prints_its_message() {
    let src = format!(
        "{HEAD}class PortError implements Error {{ constructor(public string message) {{}} }}
         #[Entry(kind: EntryKind.Cli)] function main(): void throws PortError {{ throw new PortError(\"port 80 is taken\"); }}"
    );
    for (leg, ran) in [("VM", cmd_run(&src)), ("tree-walker", cmd_treewalk(&src))] {
        let e = ran.expect_err(leg);
        assert!(
            e.contains("uncaught exception `PortError`: port 80 is taken"),
            "{leg}: {e}"
        );
    }
}

/// A message a hook computes, its own, inherited or a trait's, wherever the error ends uncaught; one whose
/// hook fails is reported by its class alone.
#[test]
fn an_error_nobody_caught_prints_the_message_its_hook_gives() {
    const TYPES: &str = "open class PortError implements Error { constructor(private int n) {}
             string message { get => \"port {this.n} is taken\"; } }
         class TcpError extends PortError { constructor() { parent.constructor(9); } }
         trait Says { string message { get => \"said\"; } }
         class SaidError implements Error { use Says; }
         class SadError implements Error { string message { get => \"{1 / this.zero()}\"; } function zero(): int { return 0; } }";
    let run = |body: &str, import: &str| {
        let src = format!(
            "{HEAD}{import}{TYPES}\n#[Entry(kind: EntryKind.Cli)] function main(): void {body}"
        );
        [cmd_run(&src), cmd_treewalk(&src)].map(|ran| ran.expect_err(body))
    };
    for (body, want) in [
        (
            "throws PortError { throw new PortError(80); }",
            "uncaught exception `PortError`: port 80 is taken",
        ),
        (
            "throws PortError { throw new TcpError(); }",
            "uncaught exception `TcpError`: port 9 is taken",
        ),
        (
            "throws SaidError { throw new SaidError(); }",
            "uncaught exception `SaidError`: said",
        ),
        (
            "throws SadError { throw new SadError(); }",
            "uncaught exception `SadError`",
        ),
    ] {
        for e in run(body, "") {
            assert!(e.contains(want), "{want}\n{e}");
            assert!(!e.contains("division"), "{e}");
        }
    }
    for e in run(
        "{ var t = spawn late(); }\nfunction late(): int throws PortError { throw new PortError(7); }",
        "",
    ) {
        assert!(e.contains("`PortError`: port 7 is taken"), "{e}");
    }
}

/// A class PHP made, which the program only declares: its field is not readable, its method is.
#[test]
fn the_message_of_a_declared_php_error_is_read_through_its_method() {
    let src = program(
        "declare function intdiv(int a, int b): int;
         declare class DivisionByZeroError implements Error { function getMessage(): string; }",
        "try { Output.printLine(\"{intdiv(1, 0)}\"); } catch (DivisionByZeroError | Error e) { Output.printLine(e.message); }",
    );
    let code = cmd_transpile(&src).expect("transpiles");
    assert!(code.contains("$e->getMessage()"), "{code}");
}
