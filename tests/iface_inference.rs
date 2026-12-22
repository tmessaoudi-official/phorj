//! A generic call learns the type arguments of an interface from a class that implements it, wherever
//! the interface stands in the parameter: under `&`, `|`, `?`, in a constructor, a method or a function
//! type. A type the call cannot take is refused even when another part of the argument is still open.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
enum Opt<T> { Some(T v), Nothing }
interface Source<T> { function get(): T; }
interface Named { function label(): string; }
open class Five implements Source<int>, Named {
  open public function get(): int { return 5; }
  open public function label(): string { return \"five\"; }
}
class Six implements Source<int>, Named {
  public function get(): int { return 6; }
  public function label(): string { return \"six\"; }
}
class Word implements Source<string>, Named {
  public function get(): string { return \"w\"; }
  public function label(): string { return \"word\"; }
}
function say(string s): bool { Output.printLine(s); return true; }
function show<T>(Source<T> s): T { return s.get(); }
function label<T>(Source<T> & Named s): string { return s.label(); }
function both<T>(Source<T> & Named s, T other): T { return s.get(); }
function orElse<T>(Source<T> | string s, T other): T { return other; }
function maybe<T>((Source<T> & Named)? s): string { return \"x\"; }
class Holder<T> {
  public mutable (Source<T> | string)? s = null;
  constructor(public T d, public Source<T>? from) {}
  public function or(Source<T> | string s): T { return this.d; }
  public static function st<U>(Source<U> & Named s): string { return s.label(); }
}
class Pick<T> { constructor(private Source<T> | string s, private T d) {} public function val(): T { return this.d; } }
class Tag<T> { constructor(private Source<T> & Named s, private T d) {} public function val(): string { return this.s.label(); } }
function pair(): Five & Named { return new Five(); }
function either(): Five | Six { return new Six(); }
function mixed(): Five | Word { return new Word(); }
";

fn program(decl: &str, body: &str) -> String {
    format!("{HEAD}{decl}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n")
}

/// Both engines print `want`, and so does PHP when it is there.
fn agrees(name: &str, decl: &str, body: &str, want: &str) {
    let src = program(decl, body);
    assert_eq!(cmd_run(&src).expect(name), want, "{name}: vm");
    assert_eq!(cmd_treewalk(&src).expect(name), want, "{name}: tree-walker");
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = cmd_transpile(&src).expect(name);
    let dir = std::env::temp_dir().join(format!("phorj_iface_infer_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.php"));
    std::fs::write(&file, php).unwrap();
    let bin = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    match std::process::Command::new(bin).arg(&file).output() {
        Ok(out) => assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{name}: php"),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").is_err(),
            "{name}: no php: {e}"
        ),
    }
}

fn refused(name: &str, decl: &str, body: &str, needle: &str) {
    let err = cmd_check(&program(decl, body)).expect_err(name);
    assert!(err.contains(needle), "{name}: expected `{needle}`: {err}");
}

#[test]
fn an_interface_behind_and_or_or_a_question_mark_is_solved() {
    for (name, body, want) in [
        ("and", "Output.printLine(label(new Five()));", "five"),
        (
            "and_explicit",
            "Output.printLine(label<int>(new Five()));",
            "five",
        ),
        (
            "and_result",
            "int n = both(new Five(), 1); Output.printLine(\"{n + 1}\");",
            "6",
        ),
        ("and_ufcs", "Output.printLine(new Five().label());", "five"),
        (
            "or",
            "Output.printLine(\"{orElse(new Five(), 3) + 1}\");",
            "4",
        ),
        ("or_plain", "Output.printLine(orElse(\"s\", \"z\"));", "z"),
        ("optional", "Output.printLine(maybe(new Five()));", "x"),
        ("optional_null", "Output.printLine(maybe<int>(null));", "x"),
        ("from_and", "Output.printLine(\"{show(pair()) + 1}\");", "6"),
        (
            "from_or",
            "Output.printLine(\"{show(either()) + 1}\");",
            "7",
        ),
        (
            "ctor_or",
            "Output.printLine(\"{new Pick(new Five(), 3).val() + 1}\");",
            "4",
        ),
        (
            "ctor_and",
            "Output.printLine(new Tag(new Five(), 3).val());",
            "five",
        ),
        ("static", "Output.printLine(Holder.st(new Six()));", "six"),
        (
            "method",
            "Holder<int> h = new Holder(2, null); Output.printLine(\"{h.or(new Five()) + 1}\");",
            "3",
        ),
        (
            "field",
            "Holder<int> h = new Holder(2, null); h.s = new Five(); Output.printLine(\"ok\");",
            "ok",
        ),
        (
            "with",
            "Holder<int> h = new Holder(2, null); Holder<int> g = h with { from = new Five() }; \
             Output.printLine(\"{g.d}\");",
            "2",
        ),
        ("bounded", "Output.printLine(\"{up(new Five())}\");", "6"),
    ] {
        agrees(
            name,
            "function up<U: Five>(U x): int { return show(x) + 1; }",
            body,
            &format!("{want}\n"),
        );
    }
}

#[test]
fn the_solved_arguments_are_held_to() {
    for (name, body, needle) in [
        (
            "and",
            "string s = both(new Five(), \"s\"); Output.printLine(s);",
            "expects",
        ),
        (
            "or",
            "string s = orElse(new Five(), \"s\"); Output.printLine(s);",
            "expects",
        ),
        (
            "two_kinds",
            "Output.printLine(\"{show(mixed())}\");",
            "expects",
        ),
        (
            "ctor",
            "Pick<string> p = new Pick(new Five(), \"s\"); Output.printLine(p.val());",
            "expects",
        ),
        (
            "field",
            "Holder<int> h = new Holder(2, null); h.s = new Word(); Output.printLine(\"ok\");",
            "Word",
        ),
        (
            "with",
            "Holder<int> h = new Holder(2, null); Holder<int> g = h with { from = new Word() }; \
             Output.printLine(\"{g.d}\");",
            "`from: Source<int>?` to `Word`",
        ),
    ] {
        refused(name, "", body, needle);
    }
}

/// A function argument is handed the declared type, so it may ask for a type above it, never one below.
/// Its open result (`new Opt.Nothing()` names no `U`) does not excuse the parameter.
#[test]
fn a_function_argument_that_asks_for_a_subclass_is_refused() {
    let decl = "function ap<T, U>(Source<T> s, (Source<T>) => Opt<U> k, U d): U {
  return match (k(s)) { Opt.Some(v) => v, Opt.Nothing => d };
}
function first<T, U>((Source<T>) => Opt<U> k, Source<T> s, U d): U { return ap(s, k, d); }
open class Animal { constructor() {} }
class Dog extends Animal { constructor() {} function bark(): string { return \"w\"; } }
class Cat extends Animal { constructor() {} }
function any<T, U>(T s, (T) => Opt<U> k, U d): U { return match (k(s)) { Opt.Some(v) => v, Opt.Nothing => d }; }";
    for (name, body) in [
        (
            "after",
            "Source<int> x = new Six(); Output.printLine(ap(x, function(Five f) => \
             if (say(f.label())) { new Opt.Nothing() } else { new Opt.Nothing() }, \"d\"));",
        ),
        (
            "before",
            "Output.printLine(first(function(Five f) => if (say(f.label())) { new Opt.Nothing() } \
             else { new Opt.Nothing() }, new Six(), \"d\"));",
        ),
        (
            "class",
            "Animal a = new Cat(); Output.printLine(any(a, function(Dog f) => if (say(f.bark())) \
             { new Opt.Nothing() } else { new Opt.Nothing() }, \"d\"));",
        ),
    ] {
        refused(name, decl, body, "expects");
    }
    agrees(
        "same",
        decl,
        "Source<int> x = new Six(); Output.printLine(ap(x, function(Source<int> f) => \
         if (say(\"{f.get()}\")) { new Opt.Nothing() } else { new Opt.Nothing() }, \"d\"));",
        "6\nd\n",
    );
}

/// What a member of `A | B` bound before it turned out not to fit says nothing to the next member.
#[test]
fn a_member_that_does_not_fit_binds_nothing() {
    agrees(
        "failed_member",
        "class Pair<A, B> { constructor(public A a, public B b) {} }
function pick<T>(Pair<T, int> | Pair<string, T> x, T other): T { return other; }",
        "bool b = pick(new Pair(\"a\", true), false); Output.printLine(\"{b}\");",
        "false\n",
    );
}

/// `new Result.Success(x)` says nothing about its error type yet, so what it holds may still be read as
/// the wider type the call settled on. A payload that takes a value stays exact.
#[test]
fn a_fresh_variant_fits_a_wider_payload() {
    let decl = "enum Res<T, E> { Ok(T value), Bad(E error) }
enum Act<T, E> { Do((T) => string run), Bad(E error) }
open class Animal { constructor() {} open function name(): string { return \"animal\"; } }
class Dog extends Animal { function name(): string { return \"dog\"; } function bark(): string { return \"woof\"; } }
class Cat extends Animal { function name(): string { return \"cat\"; } }
function okOr<T, E>(T d, Res<T, E> r): T { return match (r) { Res.Ok(v) => v, Res.Bad(e) => d }; }
function showRes<E>(Res<Animal, E> r): string { return match (r) { Res.Ok(v) => v.name(), Res.Bad(e) => \"bad\" }; }
function first<T>((T, int) r): T { (T x, int n) = r; return x; }
function act<T, E>(T t, Act<T, E> a): string { return match (a) { Act.Do(run) => run(t), Act.Bad(e) => \"bad\" }; }";
    agrees(
        "fresh_optional",
        decl,
        "int? base = null; int? a = okOr(base, new Res.Ok(4)); Output.printLine(\"{a ?? 0}\");",
        "4\n",
    );
    agrees(
        "fresh_subclass",
        decl,
        "Output.printLine(showRes(new Res.Ok(new Dog())));",
        "dog\n",
    );
    refused(
        "fresh_taking",
        decl,
        "Animal c = new Cat(); Output.printLine(act(c, new Act.Do(function(Dog d) => d.bark())));",
        "expects",
    );
    // Inside a value too: a list, a map, a tuple, another payload.
    for (name, param, arg, read) in [
        (
            "fresh_in_a_list",
            "List<Res<T, E>> r",
            "[new Res.Ok(4)]",
            "r[0]",
        ),
        (
            "fresh_in_a_map",
            "Map<string, Res<T, E>> r",
            "[\"k\" => new Res.Ok(4)]",
            "r[\"k\"]",
        ),
        (
            "fresh_in_a_tuple",
            "(Res<T, E>, int) r",
            "(new Res.Ok(4), 1)",
            "first(r)",
        ),
        (
            "fresh_in_a_payload",
            "Res<Res<T, E>, E> r",
            "new Res.Ok(new Res.Ok(4))",
            "match (r) { Res.Ok(v) => v, Res.Bad(e) => new Res.Bad(e) }",
        ),
    ] {
        agrees(
            name,
            &format!("{decl}\nfunction f<T, E>(T d, {param}): T {{ return okOr(d, {read}); }}"),
            &format!(
                "int? base = null; int? a = f(base, {arg}); Output.printLine(\"{{a ?? 0}}\");"
            ),
            "4\n",
        );
    }
    // A payload that is another enum of the parameter, on its own or beside a list of it.
    let nested = format!(
        "{decl}
enum Maybe<T> {{ Some(T v), None() }}
enum P<T, E> {{ One(Maybe<T> v), Two(Maybe<List<E>> r) }}
function pick<E>(P<Animal, E> p): string {{ return match (p) {{ P.One(o) => shown(o), P.Two(r) => \"two\" }}; }}
function shown(Maybe<Animal> o): string {{ return match (o) {{ Maybe.Some(v) => v.name(), Maybe.None() => \"none\" }}; }}"
    );
    agrees(
        "fresh_other_enum",
        &nested,
        "Output.printLine(pick(new P.One(new Maybe.Some(new Dog()))));",
        "dog\n",
    );
    // An enum that holds itself adds nothing to what its other payloads do.
    agrees(
        "fresh_recursive",
        &format!(
            "{decl}
enum Tree<T, E> {{ Leaf(T v), Node(List<Tree<T, E>> kids), Bad(E e) }}
function top<E>(Tree<Animal, E> t): string {{ return match (t) {{ Tree.Leaf(v) => v.name(), Tree.Node(k) => \"node\", Tree.Bad(e) => \"bad\" }}; }}"
        ),
        "Output.printLine(top(new Tree.Leaf(new Dog())));",
        "dog\n",
    );
    agrees(
        "fresh_optional",
        "enum Held<T, E> { One(T v), Bad(E e) }
function read<E>(Held<int?, E> h): int { return match (h) { Held.One(v) => (v ?? 0) + 1, Held.Bad(e) => 0 }; }",
        "Output.printLine(\"{read(new Held.One(4))}\");",
        "5\n",
    );
    // The other enum may hold it in a box, or give it to a function: then it stays exact.
    for (name, held) in [("box", "Box<T> b"), ("function", "(T) => string f")] {
        refused(
            &format!("fresh_other_enum_{name}"),
            &format!(
                "{decl}
class Box<T> {{ constructor(public mutable T v) {{}} }}
enum In<T> {{ Has({held}), No(T v) }}
enum P<T, E> {{ One(In<T> v), Bad(E e) }}
function pick<E>(P<Animal, E> p): string {{ return \"shown\"; }}"
            ),
            "Output.printLine(pick(new P.One(new In.No(new Dog()))));",
            "expects",
        );
    }
    // A payload that is the enum with its arguments swapped reaches the box through the other one.
    refused(
        "fresh_swapped",
        &format!(
            "{decl}
class Box<T> {{ constructor(public mutable T v) {{}} }}
enum R<T, E> {{ S(T v), B(Box<E> b), Rec(R<E, T> r) }}
function put<E>(R<Animal, E> r): string {{
    return match (r) {{ R.Rec(q) => match (q) {{ R.B(b) => set(b), default => \"\" }}, default => \"\" }};
}}
function set(Box<Animal> b): string {{ b.v = new Cat(); return \"set\"; }}"
        ),
        "Box<Dog> d = new Box(new Dog()); Output.printLine(put(new R.Rec(new R.B(d)))); Output.printLine(d.v.bark());",
        "expects",
    );
    // A value with a declared type is not fresh: its arguments stay exact.
    refused(
        "declared_subclass",
        decl,
        "Res<Dog, string> r = new Res.Ok(new Dog()); Output.printLine(showRes(r));",
        "expects `Res<Animal, string>`, found `Res<Dog, string>`",
    );
}
