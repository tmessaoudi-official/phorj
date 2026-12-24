//! What the members of a class are on every leg, where the PHP the transpiler writes once said something
//! else: the stored value under a hook, a hooked property's type, a static initializer that reads a
//! private member, and a generic class's field initializers.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

fn source(decl: &str, body: &str) -> String {
    let uses = |name: &str| decl.contains(name) || body.contains(name);
    let mut head = String::from(
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n",
    );
    for (name, import) in [
        ("Debug.", "import Core.DebugModule.Debug;"),
        ("List.", "import Core.List;"),
        ("Map.", "import Core.Map;"),
        (": Ordered", "import Core.Bound.Ordered;"),
    ] {
        if uses(name) {
            head += import;
            head += "\n";
        }
    }
    format!("{head}{decl}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n")
}

/// What the PHP of `src` prints; `None` without a `php`.
fn php(name: &str, src: &str) -> Option<String> {
    let code = cmd_transpile(src).expect(name);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("phorj_member_legs_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.php"));
    std::fs::write(&file, code).unwrap();
    let bin = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    match std::process::Command::new(bin).arg(&file).output() {
        Ok(out) => Some(String::from_utf8_lossy(&out.stdout).into_owned()),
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
    if let Some(out) = php(name, &src) {
        assert_eq!(out, want, "{name}: php");
    }
}

/// Under a `get` hook alone a write still reaches the parent's field, so PHP keeps it and every leg
/// shows it; a `set` hook that stores nothing leaves none, for `Debug.dump` and for `==`.
#[test]
fn a_replaced_field_counts_only_while_a_write_reaches_it() {
    let decl = "open class P { public mutable string y = \"y\"; }
open class G extends P { string y { get => \"h\"; } }
open class S extends P { string y { set(string v) { } } }
class Gs extends G { string y { set(string v) { } } }
class Sg extends S { string y { get => \"k\"; } }
trait Hg { string y { get => \"h\"; } }
class A extends P { use Hg; }
open class Q { public mutable string w = \"w\"; }
class M extends P, Q { string y { get => \"h\"; } }
class N extends P, Q { string y { get => \"h\"; set(string v) { } } }";
    agrees(
        "dumped",
        decl,
        "discard Debug.dump(new G()); discard Debug.dump(new S()); discard Debug.dump(new Gs()); discard Debug.dump(new Sg()); discard Debug.dump(new A());
         discard Debug.dump(new M()); discard Debug.dump(new N()); Output.printLine(new G().y);",
        "G { y: \"y\" }\nS {}\nGs {}\nSg {}\nA { y: \"y\" }\nM { w: \"w\", y: \"y\" }\nN { w: \"w\" }\nh\n",
    );
    let decl = "open class P { constructor(public mutable string y) {} }
class D extends P { string y { get => \"h\"; set(string v) { } } }
class G extends P { string y { get => \"h\"; } }";
    agrees(
        "compared",
        decl,
        "Output.printLine(\"{new D(\"a\") == new D(\"b\")} {new G(\"a\") == new G(\"b\")} {new G(\"a\") == new G(\"a\")}\");
         Output.printLine(\"{List.contains([new D(\"a\")], new D(\"b\"))}\");",
        "true false true\ntrue\n",
    );
}

/// A hook with a stored value has a type PHP must be told, as a plain field's.
#[test]
fn a_stored_hook_keeps_its_type() {
    let decl = "class Price {
    decimal amount { get => this.amount; set(decimal v) { this.amount = v; } }
    constructor(decimal d) { this.amount = d; }
}
class Bag {
    Map<string, bytes> m { get => this.m; set(Map<string, bytes> v) { this.m = v; } }
    constructor(Map<string, bytes> m) { this.m = m; }
}";
    agrees(
        "typed",
        decl,
        "Output.printLine(\"{new Price(2.50d) == new Price(2.5d)}\");
         Output.printLine(\"{List.contains([new Price(1.0d)], new Price(1d))}\");
         discard Debug.dump(new Price(2.5d)); discard Debug.dump(new Bag([\"1\" => b\"a\"]));",
        "true\ntrue\nPrice { amount: 2.5 }\nBag { m: { \"1\" => b\"61\" } }\n",
    );
}

/// A static initializer reads what its class can read.
#[test]
fn a_static_initializer_reads_a_private_member() {
    let decl = "open class B { protected static int z = 5; protected const int K = 7; }
class R extends B {
    private static int x = 2;
    private const int C = 3;
    public static int y = R.x + 1;
    public static int w = R.C + B.z + R.K;
}
class V { constructor(private int n) {} public static int y = new V(4).n + 1; }";
    agrees(
        "statics",
        decl,
        "Output.printLine(\"{R.y} {R.w} {V.y}\");",
        "3 15 5\n",
    );
}

/// A generic class's field initializers compare and list keys as its methods do.
#[test]
fn a_generic_field_initializer_knows_its_type() {
    let decl = "class Pair<T: Ordered> {
    private bool less = this.a < this.b;
    constructor(private T a, private T b) {}
    public function get(): bool { return this.less; }
}
class Keys<K> {
    private List<K> ks = Map.keys(this.m);
    constructor(private Map<K, int> m) {}
    public function has(K k): bool { return List.contains(this.ks, k); }
}
open class Base { public mutable string seen = \"\"; constructor() { this.seen = this.what(); } public open function what(): string { return \"b\"; } }
class Late<T: Ordered> extends Base {
    constructor(private T a, private T b) { parent.constructor(); }
    public function what(): string { return \"{this.a < this.b}\"; }
}";
    agrees(
        "initializers",
        decl,
        "Output.printLine(\"{new Pair(9.5d, 10d).get()} {new Pair(\"b\", \"a\").get()}\");
         Output.printLine(\"{new Keys([\"7\" => 1]).has(\"7\")} {new Keys([true => 1]).has(true)} {new Keys([7 => 1]).has(7)}\");
         Output.printLine(new Late(9.5d, 10d).seen);",
        "true false\ntrue true true\ntrue\n",
    );
}

/// A subclass cannot tell its generic parent what the keys are, so PHP is not written (DEC-882); with
/// int keys there is nothing to tell.
#[test]
fn a_generic_heir_that_reads_string_keys_is_not_transpiled() {
    let decl = "open class P<K> {
    constructor(protected Map<K, int> m) {}
    public function ks(): List<K> { return Map.keys(this.m); }
}
class C<K> extends P {
    constructor(Map<K, int> m) { parent.constructor(m); }
    public function has(K want): bool { return List.contains(this.ks(), want); }
}";
    let text = source(
        decl,
        "Output.printLine(\"{new C([\"7\" => 1]).has(\"7\")}\");",
    );
    assert_eq!(cmd_run(&text).unwrap(), "true\n");
    let err = cmd_transpile(&text).unwrap_err();
    assert!(err.contains("does not say what its `K` is"), "{err}");
    agrees(
        "int_heir",
        decl,
        "Output.printLine(\"{new C([7 => 1]).has(7)}\");",
        "true\n",
    );
}

/// A type parameter hides an alias of its name, and an alias names what it names at the top of the file.
#[test]
fn a_type_parameter_hides_an_alias_of_its_name() {
    let decl = "type T = int; type U = T; type E = int; type Row = int;
function id<T>(T x): T { T y = x; return y; }
function both<T>(T x, U n): string { return \"{n + 1}\"; }
class Bag<T> { constructor(private T v) {} function get(): T { return this.v; } function also<E>(E e, T v): E { return e; } }
enum Res<E> { Ok(E e), None }
interface Src<Row> { function next(): Row; }
class A implements Src<string> { constructor() {} function next(): string { return \"r\"; } }
function plain(T n): int { return n + 1; }";
    agrees(
        "hidden_alias",
        decl,
        "Bag<string> b = new Bag(\"q\"); Res<string> r = new Res.Ok(\"o\");
         string s = match (r) { Res.Ok(e) => e, Res.None() => \"n\" };
         Output.printLine(\"{id(\"a\")}{both(\"b\", 1)}{b.get()}{b.also(\"m\", \"z\")}{s}{new A().next()}{plain(4)}\");",
        "a2qmor5\n",
    );
}
