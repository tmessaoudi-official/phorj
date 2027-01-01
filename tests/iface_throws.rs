//! DEC-774 (a), the interface half of OVERRIDE-WIDENS-THROWS (DEC-701 (a)). An interface method may
//! declare `throws`; a call through the interface must catch or declare it; an implementation may
//! not throw more than its interface declares. `Iterator<T>` throws nothing, so a source whose reads
//! can fail (`FileSystem.lines`) is a `ThrowingIterator<T, E>`, and a `for` over it must catch `E`.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
class BadError implements Error { constructor(public string message) {} }
";

fn refused(body: &str, code: &str, needle: &str) {
    let src = format!("{HEAD}{body}");
    let err = cmd_check(&src).expect_err("the program must be refused");
    assert!(err.contains(code), "expected {code}: {err}");
    assert!(err.contains(needle), "expected `{needle}`: {err}");
}

#[test]
fn an_implementation_may_not_widen_its_interface_throws() {
    refused(
        "interface Getter { function get(): int; }
class G implements Getter { function get(): int throws BadError { throw new BadError(\"boom\"); } }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }
",
        "E-OVERRIDE-SIG",
        "a call through `Getter` would not account for it",
    );
}

#[test]
fn a_widening_through_a_parent_interface_is_refused_too() {
    refused(
        "interface Base { function get(): int; }
interface Child extends Base { function other(): int; }
class G implements Child {
  function get(): int throws BadError { throw new BadError(\"boom\"); }
  function other(): int { return 1; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }
",
        "E-OVERRIDE-SIG",
        "`get`",
    );
    // One that says nothing of the parent's type parameter, which the method may answer with its own.
    refused(
        "interface Get<T> { function get(): T?; } interface Some extends Get {}
class G<T> implements Some { function get(): T? throws BadError { throw new BadError(\"b\"); } }",
        "E-OVERRIDE-SIG",
        "`get`",
    );
}

#[test]
fn a_call_through_an_interface_must_handle_its_throws() {
    let decl = "interface TGetter { function get(): int throws BadError; }
class H implements TGetter { function get(): int throws BadError { throw new BadError(\"h\"); } }
";
    refused(
        &format!(
            "{decl}function useIt(TGetter g): int {{ return g.get(); }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"x\"); }}
"
        ),
        "E-CALL-UNHANDLED",
        "BadError",
    );
    // Through a bound type parameter and an intersection, the same.
    refused(
        &format!(
            "{decl}function useIt<T: TGetter>(T g): int {{ return g.get(); }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"x\"); }}
"
        ),
        "E-CALL-UNHANDLED",
        "BadError",
    );
    refused(
        &format!(
            "{decl}interface Named {{ function name(): string; }}
function useIt(TGetter & Named g): int {{ return g.get(); }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"x\"); }}
"
        ),
        "E-CALL-UNHANDLED",
        "BadError",
    );
    // Caught, it runs on both backends and the catch is reached.
    let src = format!(
        "{HEAD}{decl}function useIt(TGetter g): int throws BadError {{ return g.get()?; }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  try {{ Output.printLine(\"{{useIt(new H())}}\"); }} catch (BadError e) {{ Output.printLine(\"caught {{e.message}}\"); }}
}}
"
    );
    assert_eq!(cmd_treewalk(&src).unwrap(), "caught h\n");
    assert_eq!(cmd_run(&src).unwrap(), "caught h\n");
}

const FS: &str = "import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.IteratorModule;
";

#[test]
fn file_lines_are_a_throwing_iterator_not_an_iterator() {
    refused(
        &format!(
            "{FS}import Core.IteratorModule.Iterator;
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  try {{ Iterator<string> it = FileSystem.lines(\"/etc/hostname\"); }} catch (FileSystemError e) {{ }}
}}
"
        ),
        "expected `Iterator<string>`",
        "ThrowingIterator<string, FileSystemError>",
    );
    refused(
        &format!(
            "{FS}import Core.IteratorModule.ThrowingIterator;
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  ThrowingIterator<string, FileSystemError> it = FileSystem.lines(\"/etc/hostname\");
  Output.printLine(it.next());
}}
"
        ),
        "E-CALL-UNHANDLED",
        "FileSystemError",
    );
    refused(
        &format!(
            "{FS}import Core.IteratorModule.ThrowingIterator;
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  ThrowingIterator<string, FileSystemError> it = FileSystem.lines(\"/etc/hostname\");
  for (string l in it) {{ Output.printLine(l); }}
}}
"
        ),
        "E-CALL-UNHANDLED",
        "iterating this value can throw `FileSystemError`",
    );
}

#[test]
fn a_caught_loop_over_a_throwing_iterator_agrees_on_every_leg() {
    let dir = std::env::temp_dir().join(format!("phorj-iface-throws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("in.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let src = format!(
        "{HEAD}{FS}import Core.IteratorModule.ThrowingIterator;
function countLines(ThrowingIterator<string, FileSystemError> it): int throws FileSystemError {{
  mutable int n = 0;
  for (string l in it) {{ Output.printLine(l); n = n + 1; }}
  return n;
}}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  try {{
    Output.printLine(\"{{countLines(FileSystem.lines(\"{0}\"))}}\");
    discard countLines(FileSystem.lines(\"{0}.absent\"));
  }} catch (FileSystemError e) {{ Output.printLine(\"caught\"); }}
}}
",
        file.display()
    );
    let expected = "one\ntwo\n2\ncaught\n";
    assert_eq!(cmd_treewalk(&src).unwrap(), expected, "interpreter");
    assert_eq!(cmd_run(&src).unwrap(), expected, "VM");
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let have_php = std::env::var("PHORJ_SKIP_PHP").as_deref() != Ok("1")
        && std::process::Command::new(&php)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
    if !have_php {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
    } else {
        let code = cmd_transpile(&src).expect("transpiles");
        let php_file = dir.join("prog.php");
        std::fs::write(&php_file, code).unwrap();
        let out = std::process::Command::new(&php)
            .arg(&php_file)
            .output()
            .expect("php runs");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            expected,
            "php; stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_close_that_widens_closable_is_refused() {
    refused(
        "interface Closable { function close(): void; }
class Handle implements Closable { function close(): void throws BadError { throw new BadError(\"x\"); } }
#[Entry(kind: EntryKind.Cli)] function main(): void { using (Handle h = new Handle()) { Output.printLine(\"in\"); } }
",
        "E-OVERRIDE-SIG",
        "a call through `Closable` would not account for it",
    );
}

#[test]
fn a_call_through_a_generic_interface_names_the_bound_error() {
    // `E` is substituted with the receiver's type arguments: the diagnostic names `BadError`, not `E`.
    refused(
        "interface Src<T, E> { function pull(): T throws E; }
class OtherError implements Error { constructor(public string message) {} }
function f(Src<int, BadError> s): int throws OtherError { return s.pull(); }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }
",
        "E-CALL-UNHANDLED",
        "can throw `BadError`",
    );
}

#[test]
fn a_throwing_iterator_implementation_is_pointed_at_throwing_iterator() {
    let src = format!(
        "{HEAD}import Core.IteratorModule; import Core.IteratorModule.Iterator;
class It implements Iterator<int> {{
  function hasNext(): bool {{ return false; }}
  function next(): int throws BadError {{ throw new BadError(\"x\"); }}
}}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"x\"); }}
"
    );
    let err = cmd_check(&src).expect_err("must be refused");
    assert!(err.contains("E-OVERRIDE-SIG"), "{err}");
    assert!(
        err.contains("ThrowingIterator<T, BadError>"),
        "the hint names the interface to use: {err}"
    );
}

#[test]
fn a_widening_inherited_from_a_parent_class_is_refused_too() {
    // `C` gets `get` from `B`, not from its own body: the throws it brings still may not exceed
    // what `Getter` declares.
    refused(
        "interface Getter { function get(): int; }
open class B { function get(): int throws BadError { throw new BadError(\"boom\"); } }
class C extends B implements Getter {}
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }
",
        "E-OVERRIDE-SIG",
        "a call through `Getter` would not account for it",
    );
}

const THROWER: &str =
    "class G implements Q { function m(): void throws BadError { throw new BadError(\"boom\"); } }
#[Entry(kind: EntryKind.Cli)] function main(): void { P p = new G(); p.m(); }
";

#[test]
fn an_interface_may_not_widen_the_throws_of_the_one_it_extends() {
    // A `Q` is used as a `P`, whose `m` throws nothing: the error would escape uncaught. Refused at
    // the interface itself, with no class to implement it.
    let quiet =
        "#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }\n";
    for rest in [THROWER, quiet] {
        refused(
            &format!(
                "interface P {{ function m(): void; }}
interface Q extends P {{ function m(): void throws BadError; }}
{rest}"
            ),
            "E-OVERRIDE-SIG",
            "a call through `P` would not account for it",
        );
    }
}

#[test]
fn a_class_answers_every_declaration_its_interface_inherits() {
    // `Q` takes `m` from both parents: the class may throw what the first allows, not the second.
    refused(
        &format!(
            "interface T {{ function m(): void throws BadError; }}
interface P {{ function m(): void; }}
interface Q extends T, P {{}}
{THROWER}"
        ),
        "E-OVERRIDE-SIG",
        "a call through `P` would not account for it",
    );
}

#[test]
fn an_interface_keeps_the_signature_of_a_method_it_redeclares() {
    let main = "#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }\n";
    refused(
        &format!(
            "interface P {{ function m(int a): int; }}
interface Q extends P {{ function m(string a): string; }}
{main}"
        ),
        "E-IFACE-SIG",
        "redeclares `m` with another signature than `P`",
    );
    refused(
        &format!(
            "interface P {{ function m(int a): int; }}
interface R {{ function m(string a): int; }}
interface Q extends P, R {{}}
{main}"
        ),
        "E-IFACE-SIG",
        "gets `m` from both `P` and `R`",
    );
    // The same signature again, a narrower `throws` and a diamond are fine.
    let ok = format!(
        "{HEAD}interface P {{ function m(int a): int throws BadError; }}
interface Q extends P {{ function m(int a): int; }}
interface R extends P {{}}
interface S extends Q, R {{}}
class G implements S {{ function m(int a): int {{ return a + 1; }} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Q q = new G(); Output.printLine(\"{{q.m(1)}}\"); }}
"
    );
    assert_eq!(cmd_treewalk(&ok).unwrap(), "2\n");
    assert_eq!(cmd_run(&ok).unwrap(), "2\n");
}

#[test]
fn a_clause_may_not_pick_a_method_that_throws_more() {
    // `C` is used as a `B2` too, whose `m` throws nothing.
    refused(
        "open class B1 { open function m(): void throws BadError { throw new BadError(\"boom\"); } }
open class B2 { open function m(): void { Output.printLine(\"quiet\"); } }
class C extends B1, B2 { use B1.m; }
#[Entry(kind: EntryKind.Cli)] function main(): void { B2 b = new C(); b.m(); }
",
        "E-OVERRIDE-SIG",
        "a call through `B2` would not account for it",
    );
}

#[test]
fn an_aliased_implements_argument_is_read_as_the_type_it_names() {
    let src = format!(
        "{HEAD}type Fail = BadError;
interface Src<T, E> {{ function pull(): T throws E; }}
class S implements Src<int, Fail> {{ function pull(): int throws BadError {{ return 4; }} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  Src<int, BadError> s = new S();
  try {{ Output.printLine(\"{{s.pull()}}\"); }} catch (BadError e) {{ Output.printLine(e.message); }}
}}
"
    );
    assert_eq!(cmd_treewalk(&src).unwrap(), "4\n");
    assert_eq!(cmd_run(&src).unwrap(), "4\n");
}

#[test]
fn a_qualified_type_in_an_implements_argument_is_the_imported_one() {
    let src = format!(
        "{HEAD}import Core.FileSystemModule; import Core.FileSystemModule.FileSystemError;
interface Src<T, E> {{ function pull(): T throws E; }}
class S implements Src<int, FileSystemModule.FileSystemError> {{
  function pull(): int throws FileSystemError {{ return 4; }}
}}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  Src<int, FileSystemError> s = new S();
  try {{ Output.printLine(\"{{s.pull()}}\"); }} catch (FileSystemError e) {{ Output.printLine(e.message); }}
}}
"
    );
    assert_eq!(cmd_treewalk(&src).unwrap(), "4\n");
    assert_eq!(cmd_run(&src).unwrap(), "4\n");
}

#[test]
fn an_interface_method_throws_error_types_only() {
    let main = "#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }\n";
    refused(
        &format!("interface I {{ function m(): int throws string; }}\n{main}"),
        "E-THROW-TYPE",
        "a thrown type must implement `Error`",
    );
    let generic = format!(
        "{HEAD}interface I<E> {{ function m(): int throws E; }}
interface J {{ function m(): int throws BadError; }}\n{main}"
    );
    cmd_check(&generic).expect("a type parameter is judged where it is bound");
}

/// `extends` gives a generic parent no type arguments, but what the parent declares without its type
/// parameter still binds, and nothing that reaches it that way is a `Source<string>`.
#[test]
fn an_interface_keeps_what_its_generic_parent_declares() {
    let main = "#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }\n";
    refused(
        &format!(
            "interface Source<T> {{ function size(): int; }}
interface Risky extends Source {{ function size(): int throws BadError; }}
{main}"
        ),
        "E-OVERRIDE-SIG",
        "`size`",
    );
    refused(
        &format!(
            "interface Source<T> {{ function size(): int; }}
interface Text extends Source {{ function size(): string; }}
{main}"
        ),
        "E-IFACE-SIG",
        "`size`",
    );
    refused(
        &format!(
            "interface Source<T> {{ function get(): T; }}
interface Text extends Source {{ function get(): string; }}
class C implements Text {{ function get(): string {{ return \"s\"; }} }}
function add(Source<int> s): int {{ return s.get() + 1; }}
function call(C c): int {{ return add(c); }}
{main}"
        ),
        "`add` argument 1 expects `Source<int>`, found `C`",
        "",
    );
    // Where the parent says a type parameter, the child gives the type: a return, and a `throws`.
    let src = format!(
        "{HEAD}interface Source<T, E> {{ function get(): T throws E; }}
interface Text extends Source {{ function get(): string throws BadError; }}
class C implements Text {{ function get(): string throws BadError {{ return \"s\"; }} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  Text t = new C(); try {{ Output.printLine(t.get()); }} catch (BadError e) {{ }}
}}
"
    );
    assert_eq!(cmd_run(&src).expect("runs"), "s\n");
    // A generic class between them says no more: its own parameter has no value here.
    refused(
        &format!(
            "interface Source<T> {{ function get(): T; }}
open class Held<T> implements Source<T> {{ constructor(private T v) {{}} function get(): T {{ return this.v; }} }}
class Name extends Held {{ constructor() {{ parent.constructor(\"n\"); }} }}
function add(Source<int> s): int {{ return s.get() + 1; }}
function call(Name n): int {{ return add(n); }}
{main}"
        ),
        "`add` argument 1 expects `Source<int>`, found `Name`",
        "",
    );
}

/// A class takes the type arguments its ancestor gives an interface.
#[test]
fn a_subclass_keeps_the_type_arguments_of_an_inherited_interface() {
    let decl = "interface Source<T> { function get(): T; }
open class Five implements Source<int> { function get(): int { return 5; } }
class Sub extends Five {}
function add(Source<int> s): int { return s.get() + 1; }
function shout(Source<string> s): string { return s.get(); }
";
    refused(
        &format!("{decl}#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(shout(new Sub())); }}\n"),
        "`shout` argument 1 expects `Source<string>`, found `Sub`",
        "",
    );
    let src = format!("{HEAD}{decl}#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{add(new Sub())}}\"); }}\n");
    assert_eq!(cmd_run(&src).expect("runs"), "6\n");
    assert_eq!(cmd_treewalk(&src).expect("runs"), "6\n");
}

/// `throws A | B` on an interface method is the two types, as on any method.
#[test]
fn an_interface_method_may_throw_a_union() {
    let src = format!(
        "{HEAD}class WorseError implements Error {{ constructor(public string message) {{}} }}
interface Getter {{ function get(int n): int throws BadError | WorseError; }}
class G implements Getter {{ function get(int n): int throws BadError {{ throw new BadError(\"b{{n}}\"); }} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  Getter g = new G();
  try {{ discard g.get(3); }} catch (BadError e) {{ Output.printLine(e.message); }} catch (WorseError e) {{ Output.printLine(\"w\"); }}
}}
"
    );
    assert_eq!(cmd_run(&src).expect("runs"), "b3\n");
    assert_eq!(cmd_treewalk(&src).expect("runs"), "b3\n");
}
