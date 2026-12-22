//! DEC-608: inside a property's own hook, the property of that object is its stored value, on every leg.
//! A function the hook calls, and the same property of another object, run the hook again.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output; import Core.DebugModule.Debug; import Core.String;
";

fn source(decl: &str, body: &str) -> String {
    format!("{HEAD}{decl}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n")
}

/// What the PHP of `src` prints and whether it ended well; `None` without a `php`.
fn php(name: &str, src: &str) -> Option<(String, bool)> {
    let code = cmd_transpile(src).expect(name);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("phorj_hook_store_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.php"));
    std::fs::write(&file, code).unwrap();
    let bin = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    match std::process::Command::new(bin).arg(&file).output() {
        Ok(out) => Some((
            String::from_utf8_lossy(&out.stdout).into_owned(),
            out.status.success(),
        )),
        Err(e) => {
            assert!(
                std::env::var("PHORJ_REQUIRE_PHP").is_err(),
                "{name}: no php: {e}"
            );
            None
        }
    }
}

fn agrees(name: &str, decl: &str, body: &str, want: &str) {
    let src = source(decl, body);
    assert_eq!(cmd_run(&src).expect(name), want, "{name}: vm");
    assert_eq!(cmd_treewalk(&src).expect(name), want, "{name}: tree-walker");
    if let Some((out, _)) = php(name, &src) {
        assert_eq!(out, want, "{name}: php");
    }
}

const DOG: &str = "open class Dog {
    string name { get => \"<\" + this.name + \">\"; set(string v) { this.name = v + \"!\"; } }
}";

#[test]
fn a_hook_reads_and_writes_its_own_store() {
    agrees(
        "both",
        DOG,
        "Dog d = new Dog(); d.name = \"x\"; Output.printLine(d.name); d.name = d.name; Output.printLine(d.name);",
        "<x!>\n<<x!>!>\n",
    );
    agrees(
        "operand",
        "class Counter { int n { get => this.n + 1; set(int v) { this.n = v; this.n += 5; } } }",
        "Counter c = new Counter(); c.n = 1; Output.printLine(\"{c.n * 2}\"); c.n += 1; Output.printLine(\"{c.n}\");",
        "14\n14\n",
    );
    agrees(
        "loop",
        "class Sum { int n { get => this.n; set(int v) { this.n = v % 1000; } } constructor() { this.n = 0; } }
function run(): int { Sum s = new Sum(); mutable int i = 0; while (i < 20000) { s.n = s.n + i; i = i + 1; } return s.n; }",
        "Output.printLine(\"{run()}\");",
        "0\n",
    );
}

/// A child inherits the hook with its store; one that declares a promoted field again as a hook writes the
/// field's own slot at construction.
#[test]
fn a_child_shares_the_store() {
    agrees(
        "inherited",
        &format!("{DOG}\nclass Pup extends Dog {{}}\nclass Loud extends Dog {{ string name {{ get => String.upperCase(this.name); }} }}"),
        "Dog p = new Pup(); p.name = \"a\"; Dog l = new Loud(); l.name = \"b\"; Output.printLine(p.name + l.name);",
        "<a!>B!\n",
    );
    agrees(
        "promoted",
        "open class Animal { constructor(public open mutable string name) {} }
class Dog extends Animal { string name { get => \"<\" + this.name + \">\"; set(string v) { this.name = v + \"!\"; } } }",
        "Animal a = new Dog(\"rex\"); Output.printLine(a.name);",
        "<rex!>\n",
    );
}

/// Another object of the class runs its hook, and so does a method the hook calls.
#[test]
fn only_the_running_hook_on_its_object_sees_the_store() {
    agrees(
        "other_object",
        "class Node { constructor(public Node? next) {} int v { get => this.v + (this.next?.v ?? 0); set(int x) { this.v = x; } } }",
        "Node a = new Node(null); a.v = 1; Node b = new Node(a); b.v = 10; Output.printLine(\"{b.v}\");",
        "11\n",
    );
    agrees(
        "same_object_by_another_name",
        "class Me { int v { get => this.v + 1; set(int x) { Me me = this; me.v = x * 2; this.v = me.v + 1; } } }",
        "Me s = new Me(); s.v = 3; Output.printLine(\"{s.v}\");",
        "8\n",
    );
    agrees(
        "called_method",
        "class Deep { public mutable int seen = 0; int v { get => this.v + 1; set(int x) { this.v = x; this.seen = this.twice(); } }
    function twice(): int { return this.v * 2; } }",
        "Deep d = new Deep(); d.v = 4; Output.printLine(\"{d.seen} {d.v}\");",
        "10 5\n",
    );
}

/// `Debug.dump` shows a store some hook of the class uses, and hides one no hook can reach.
#[test]
fn a_dump_shows_the_store() {
    agrees(
        "dump",
        &format!("{DOG}\nclass Mute extends Dog {{ string name {{ get => \"v\"; set(string v) {{}} }} }}"),
        "Dog d = new Dog(); d.name = \"x\"; Dog m = new Mute(); m.name = \"y\"; discard Debug.dump(d); discard Debug.dump(m);",
        "Dog { name: \"x!\" }\nMute {}\n",
    );
}

#[test]
fn a_store_read_before_it_is_set_faults() {
    let src = source(DOG, "Output.printLine(new Dog().name);");
    for (leg, out) in [("vm", cmd_run(&src)), ("tree-walker", cmd_treewalk(&src))] {
        let err = out.expect_err(leg);
        assert!(err.contains("no field `name` on `Dog`"), "{leg}: {err}");
    }
    if let Some((out, ok)) = php("unset", &src) {
        assert!(!ok && !out.contains('<'), "php printed {out}");
    }
}

/// PHP has no place for the store of a hook that reaches a class through several parents.
#[test]
fn a_store_through_several_parents_does_not_transpile() {
    let src = source(
        &format!("{DOG}\nopen class Tag {{}}\nclass Both extends Dog, Tag {{}}"),
        "Both b = new Both(); b.name = \"x\"; Output.printLine(b.name);",
    );
    assert_eq!(cmd_run(&src).expect("vm"), "<x!>\n");
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), "<x!>\n");
    let err = cmd_transpile(&src).expect_err("the PHP leg");
    assert!(err.contains("uses its own stored value"), "{err}");
}
