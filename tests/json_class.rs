//! DEC-760 / DEC-769 — `Json.decode<T>(text)` and `Json.encode(value)`: the reader and the writer the
//! compiler generates from a class's public constructor parameters. Every program runs on the VM, the
//! tree-walker and the transpiled PHP.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = r#"package Main;
import Core.Output;
import Core.Json;
import Core.Map;
import Core.List;
import Core.Result;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
"#;

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = std::process::Command::new(&cand)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP php leg: php not found — set PHORJ_REQUIRE_PHP=1 to require it");
    }
    ok.then_some(cand)
}

fn every_leg(tag: &str, src: &str, expected: &str) {
    assert_eq!(
        cmd_treewalk(src).expect("tree-walker"),
        expected,
        "tree-walker"
    );
    assert_eq!(cmd_run(src).expect("VM"), expected, "VM");
    let Some(php) = php_bin() else { return };
    let dir = std::env::temp_dir().join(format!("phorj-jc-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.php");
    std::fs::write(&file, cmd_transpile(src).expect("transpiles")).unwrap();
    let out = std::process::Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "PHP");
}

#[test]
fn the_ruled_programs() {
    let src = format!(
        "{HEAD}{}",
        r#"class Repo { constructor(public string name, public int stars) {} }
class Lenient { constructor(public string name, public string? url, public int stars = 0) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    match (Json.decode<Repo>("\{\"name\":\"phorj\",\"stars\":42\}")) {
        Result.Success(r) => Output.printLine("{r.name} {r.stars}\n{Json.encode(r)}"),
        Result.Failure(e) => Output.printLine(e.message)
    };
    match (Json.decode<Repo>("\{\"name\":\"phorj\",\"stars\":\"many\"\}")) {
        Result.Success(r) => Output.printLine("read"),
        Result.Failure(e) => Output.printLine("{e.message}|{e.reason}|{e.offset ?? -1}")
    };
    match (Json.decode<Lenient>("\{\"name\":\"phorj\",\"extra\":1\}")) {
        Result.Success(r) => Output.printLine("name={r.name}, stars={r.stars}, url={r.url ?? "null"}"),
        Result.Failure(e) => Output.printLine(e.message)
    };
}
"#
    );
    every_leg(
        "ruled",
        &src,
        "phorj 42\n{\"name\":\"phorj\",\"stars\":42}\n\
         stars: expected int, found string|expected int, found string|-1\n\
         name=phorj, stars=0, url=null\n",
    );
}

const SHAPES: &str = r#"enum Kind { Small, Large }
class Owner { constructor(public string login, public int id) {} }
class Node { constructor(public string name, public List<Node> children) {} }
class All {
    constructor(
        public bool b, public float f, public Json any, public Kind k, public Owner owner,
        public List<int> ns, public Map<string, Owner> people, public Kind? maybe,
        public List<Owner?>? sparse, public Kind d = new Kind.Large(), public string? s = "x"
    ) {}
}
function show(string text): void {
    match (Json.decode<All>(text)) {
        Result.Success(a) => Output.printLine(Json.encode(a)),
        Result.Failure(e) => Output.printLine(e.message)
    };
}
"#;

#[test]
fn every_shape_nests_both_ways() {
    let src = format!(
        "{HEAD}{SHAPES}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    string rest = "\"any\":[1,null],\"k\":\"Small\",\"owner\":\{\"login\":\"a\",\"id\":1\},\"ns\":[1,2],\"people\":\{\"x\":\{\"id\":2,\"login\":\"b\"\}\}";
    show("\{\"b\":true,\"f\":1.5,{rest}\}");
    // JSON has one number type, and a whole float is written without a point.
    show("\{\"b\":true,\"f\":3,{rest},\"maybe\":\"Large\",\"sparse\":[null,\{\"login\":\"c\",\"id\":3\}],\"d\":\"Small\",\"s\":null\}");
    match (Json.decode<Node>("\{\"name\":\"r\",\"children\":[\{\"name\":\"c\",\"children\":[]\}]\}")) {
        Result.Success(n) => Output.printLine("{n.children[0].name} {Json.encode(n)}"),
        Result.Failure(e) => Output.printLine(e.message)
    };
    match (Json.decode<List<int>>("[1,2]")) {
        Result.Success(l) => Output.printLine("{l[1] + 1}"),
        Result.Failure(e) => Output.printLine(e.message)
    };
    match (Json.decode<int?>("null")) {
        Result.Success(n) => Output.printLine("{n ?? 9}"),
        Result.Failure(e) => Output.printLine(e.message)
    };
    Output.printLine(Json.encode(["a" => 1, "b" => 2]));
    Output.printLine(Json.encode("é/") + Json.encode(true));
    // A call inside a call: the inner text is a string of the outer document.
    Output.printLine(Json.encode([Json.encode(new Owner("n", 1))]));
}
"#
    );
    every_leg(
        "shapes",
        &src,
        concat!(
            r#"{"b":true,"f":1.5,"any":[1,null],"k":"Small","owner":{"login":"a","id":1},"ns":[1,2],"people":{"x":{"login":"b","id":2}},"maybe":null,"sparse":null,"d":"Large","s":"x"}"#,
            "\n",
            r#"{"b":true,"f":3,"any":[1,null],"k":"Small","owner":{"login":"a","id":1},"ns":[1,2],"people":{"x":{"login":"b","id":2}},"maybe":"Large","sparse":[null,{"login":"c","id":3}],"d":"Small","s":null}"#,
            "\n",
            r#"c {"name":"r","children":[{"name":"c","children":[]}]}"#,
            "\n3\n9\n",
            r#"{"a":1,"b":2}"#,
            "\n",
            r#""\u00e9\/"true"#,
            "\n",
            r#"["{\"login\":\"n\",\"id\":1}"]"#,
            "\n"
        ),
    );
}

#[test]
fn an_error_says_where_it_stands() {
    let src = format!(
        "{HEAD}{SHAPES}{}",
        r#"class Tiny { constructor(public Owner o, public List<int> ns, public Map<string, int> m, public Kind k) {} }
function small(string text): void {
    match (Json.decode<Tiny>(text)) {
        Result.Success(_) => Output.printLine("read"),
        Result.Failure(e) => Output.printLine(e.message)
    };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    string o = "\"o\":\{\"login\":\"a\",\"id\":1\}";
    small("[]");
    small("\{\}");
    small("\{\"o\":\{\"login\":\"a\"\}\}");
    small("\{\"o\":\{\"login\":\"a\",\"id\":1.5\}\}");
    small("\{\"o\":null\}");
    small("\{{o}\}");
    small("\{{o},\"ns\":[1,true]\}");
    small("\{{o},\"ns\":[],\"m\":\{\"a b\":[]\}\}");
    small("\{{o},\"ns\":[],\"m\":\{\},\"k\":\"Huge\"\}");
    small("\{{o},\"ns\":[],\"m\":\{\},\"k\":7\}");
    small("\{{o},\"ns\":[],\"m\":\{\},\"k\":\"Small\"\}");
    small("\{");
}
"#
    );
    every_leg(
        "errors",
        &src,
        "expected object, found list\n\
         o: expected object, found nothing\n\
         o.id: expected int, found nothing\n\
         o.id: expected int, found float\n\
         o: expected object, found null\n\
         ns: expected list, found nothing\n\
         ns[1]: expected int, found bool\n\
         m.a b: expected int, found list\n\
         k: expected one of Small, Large, found \"Huge\"\n\
         k: expected one of Small, Large, found int\n\
         read\n\
         byte 1: unexpected end of input\n",
    );
}

/// The type of the text a call gives must be known to the VM as an operand type (`+` on two results).
#[test]
fn the_results_are_ordinary_operands() {
    let src = format!(
        "{HEAD}{}",
        r#"class P { constructor(public int x) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(Json.encode(new P(1)) + Json.encode(new P(2)));
    P p = Result.getOrElse(Json.decode<P>("\{\"x\":4\}"), new P(0));
    Output.printLine("{p.x + 1}");
    // Another name for the module, and the functions imported by name.
    Output.printLine(List.map([new P(3)], function(P q): string { return Json.encode(q); })[0]);
}
"#
    );
    every_leg("operands", &src, "{\"x\":1}{\"x\":2}\n5\n{\"x\":3}\n");
}

/// A renamed module, and classes named like the support functions' own kinds.
#[test]
fn an_alias_and_unlucky_names_reach_the_same_code() {
    let src = r#"package Main;
import Core.Output;
import Core.Json as J;
import Core.Result;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
class Optional { constructor(public int x) {} }
class All { constructor(public Optional o, public TypeOptional t) {} }
class TypeOptional { constructor(public string s) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    All none = new All(new Optional(0), new TypeOptional(""));
    All a = Result.getOrElse(J.decode<All>("\{\"o\":\{\"x\":4\},\"t\":\{\"s\":\"a\"\}\}"), none);
    Output.printLine("{a.o.x}{a.t.s} {J.encode(a)}");
}
"#;
    every_leg("alias", src, "4a {\"o\":{\"x\":4},\"t\":{\"s\":\"a\"}}\n");
}

#[test]
fn a_type_without_a_json_form_is_refused_at_check_time() {
    let refused = |decl: &str, ty: &str, why: &str| {
        let src = format!(
            "{HEAD}{decl}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ \
             var r = Json.decode<{ty}>(\"1\"); Output.printLine(\"done\"); }}\n"
        );
        let err = cmd_check(&src).expect_err(ty);
        assert!(err.contains("[E-JSON-TYPE]"), "{ty}: {err}");
        assert!(err.contains(why), "{ty}: {err}");
    };
    let class = |param: &str| format!("class C {{ constructor({param}) {{}} }}");
    refused(&class("public decimal d"), "C", "`C.d` is a `decimal`");
    refused(&class("public bytes d"), "C", "`C.d` is a `bytes`");
    refused(
        &class("public int | string d"),
        "C",
        "nothing in the document tells which one",
    );
    refused(&class("public Map<int, int> d"), "C", "keys are strings");
    refused(&class("public Set<int> d"), "C", "use a `List`");
    refused(&class("int d"), "C", "`d` is not a public field");
    refused(&class("private int d"), "C", "`d` is not a public field");
    refused("class C {}", "C", "no parameter");
    refused(
        "abstract class C { constructor(public int d) {} }",
        "C",
        "abstract",
    );
    refused(
        "class C { private constructor(public int d) {} }",
        "C",
        "not public",
    );
    refused(
        "class C<T> { constructor(public T d) {} }",
        "C<int>",
        "generic",
    );
    refused("interface I {}", "I", "only a class can be built");
    refused("enum E: string { A = \"a\" }", "E", "by name or by value");
    refused("enum E { A(int n), B }", "List<E>", "holds a value");
    // The nested class is the one named.
    refused(
        "class In { constructor(public bytes b) {} } class C { constructor(public List<In> d) {} }",
        "C",
        "`In.b` is a `bytes`",
    );
}

#[test]
fn a_library_type_is_refused_and_encode_refuses_the_same() {
    let src = r#"package Main;
import Core.Output;
import Core.Json;
import Core.Time;
import Core.Time.Date;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
class C { constructor(public Date d) {} }
function f(C c): string { return Json.encode(c); }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("x"); }
"#;
    let err = cmd_check(src).expect_err("a date");
    assert!(
        err.contains("[E-JSON-TYPE]") && err.contains("library type"),
        "{err}"
    );
}

#[test]
fn decode_names_its_type() {
    let src = format!(
        "{HEAD}{}",
        r#"class P { constructor(public int x) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Result<P, JsonError> r = Json.decode("1");
    Output.printLine("x");
}
"#
    )
    .replace(
        "import Core.Json;",
        "import Core.Json;\nimport Core.Json.JsonError;",
    );
    let err = cmd_check(&src).expect_err("no type");
    assert!(err.contains("[E-JSON-DECODE-NO-TYPE]"), "{err}");
}

/// What is not used is not in the output: decoding one class of two ints brings no writer and no map or
/// list code.
#[test]
fn the_php_holds_only_what_the_program_uses() {
    let src = format!(
        "{HEAD}{}",
        r#"class P { constructor(public int x) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    P p = Result.getOrElse(Json.decode<P>("\{\"x\":4\}"), new P(0));
    Output.printLine("{p.x}");
}
"#
    );
    let php = cmd_transpile(&src).unwrap();
    assert!(php.contains("function phorjJsonReadTypeP("), "{php}");
    for absent in [
        "phorjJsonWrite",
        "phorjJsonReadList",
        "phorjJsonReadMap",
        "phorjJsonReadFloat",
    ] {
        assert!(!php.contains(absent), "{absent}:\n{php}");
    }
}

/// In a project a class carries its package's name, and the calls may stand in the package itself: in a
/// method, a static, a lambda. Run through the shipped binary, which loads the files.
#[test]
fn a_class_of_a_package() {
    let dir = std::env::temp_dir().join(format!("phorj-jc-project-{}", std::process::id()));
    let model = dir.join("src/Acme/Model");
    std::fs::create_dir_all(&model).unwrap();
    std::fs::write(
        model.join("Kind.phg"),
        "package Acme.Model;\n\npublic enum Kind { Lib, App }\n",
    )
    .unwrap();
    std::fs::write(
        model.join("Repo.phg"),
        r#"package Acme.Model;

import Core.Json;
import Core.Json.JsonError;
import Core.Result;
import Acme.Model.Kind;

public class Repo {
    constructor(public string name, public Kind kind, public Repo? parent, public Kind next = new Kind.App()) {}

    function text(): string { return Json.encode(this); }
    static function read(string s): Result<Repo, JsonError> { return Json.decode<Repo>(s); }
}
"#,
    )
    .unwrap();
    let main = dir.join("src/main.phg");
    std::fs::write(
        &main,
        r#"package Main;

import Core.Output;
import Core.Json;
import Core.List;
import Core.Result;
import Acme.Model.Kind;
import Acme.Model.Repo;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

class Box { constructor(public Repo repo, public int n = 5) {} }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Repo none = new Repo("none", new Kind.Lib(), null);
    Repo r = Result.getOrElse(Repo.read("\{\"name\":\"a\",\"kind\":\"App\"\}"), none);
    Output.printLine(r.text());
    List<string> all = List.map([none, r], function(Repo x): string => Json.encode(x));
    Output.printLine("{all[0] == none.text()} {all[1] == r.text()}");
    Box b = Result.getOrElse(Json.decode<Box>("\{\"repo\":{r.text()}\}"), new Box(none));
    Output.printLine("{b.n + 1} {b.repo.name}");
    match (Json.decode<List<Box>>("[\{\"repo\":\{\"name\":\"a\",\"kind\":\"No\"\}\}]")) {
        Result.Success(_) => Output.printLine("read"),
        Result.Failure(e) => Output.printLine(e.message)
    };
}
"#,
    )
    .unwrap();
    let expected = concat!(
        r#"{"name":"a","kind":"App","parent":null,"next":"App"}"#,
        "\ntrue true\n6 a\n",
        "[0].repo.kind: expected one of Lib, App, found \"No\"\n"
    );
    let phg = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_phg"))
            .args(args)
            .arg(&main)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {err}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert_eq!(phg(&["run"]), expected);
    assert_eq!(phg(&["run", "--tree-walker"]), expected);
    let code = phg(&["transpile"]);
    if let Some(php) = php_bin() {
        let file = dir.join("prog.php");
        std::fs::write(&file, code).unwrap();
        let out = std::process::Command::new(php)
            .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "PHP");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
