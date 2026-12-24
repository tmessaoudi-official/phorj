//! The `empty` value is not `null`: PHP, which has one nothing, must keep the two apart.

use crate::{agrees, program};

const TYPES: &str = "function side(): empty { }
function early(bool b): empty { if (b) { return; } Output.printLine(\"late\"); }
function maybe(bool b): empty? { if (b) { return null; } return side(); }
function noop(): void { }
class Cell { constructor(public empty? e) {} function get(): empty? { return this.e; } }";

fn runs(imports: &[&str], main: &str, want: &str) {
    agrees(&program(imports, TYPES, main), want);
}

#[test]
fn an_optional_empty_is_not_null() {
    runs(
        &[],
        "Output.printLine(\"{maybe(true) is null} {maybe(false) is null}\");",
        "true false\n",
    );
    let shown = "Output.printLine(match (x) { null => \"null\", default => \"empty\" });";
    runs(&[], &format!("empty? x = side(); {shown}"), "empty\n");
    runs(&[], &format!("empty? x = maybe(true); {shown}"), "null\n");
    let bound = "empty? x = maybe(false); if (var y = x) { Output.printLine(\"some\"); } else { Output.printLine(\"none\"); }";
    runs(&[], bound, "some\n");
    let fallback =
        "empty? x = maybe(false); empty y = x ?? early(false); Output.printLine(\"{y is null}\");";
    runs(&[], fallback, "false\n");
    runs(
        &[],
        "empty? x = maybe(true); empty y = x ?? early(false); Output.printLine(\"{y is null}\");",
        "late\nfalse\n",
    );
}

#[test]
fn a_forced_empty_does_not_fault() {
    let main = "empty? x = maybe(false); empty y = x!; Output.printLine(\"{y is null}\");";
    runs(&[], main, "false\n");
}

#[test]
fn an_empty_in_a_container_or_a_field() {
    let main = "Map<string, empty> m = [\"a\" => side()]; List<empty> xs = [side(), noop()]; \
                Output.printLine(\"{Map.get(m, \"a\") is null} {Map.get(m, \"b\") is null} {xs[0] is null} {xs[1] is null}\"); \
                Cell a = new Cell(side()); Cell b = new Cell(null); \
                Output.printLine(\"{a.e is null} {a.get() is null} {b.e is null} {a == new Cell(side())} {a == b}\");";
    runs(
        &["Core.Map"],
        main,
        "false true false false\nfalse false true true false\n",
    );
}

#[test]
fn an_empty_through_a_type_parameter() {
    let types = format!(
        "{TYPES}\nfunction isNull<T>(T x): bool {{ return x is null; }}\nfunction same<T>(T x): T? {{ return x; }}\nclass Box<T> {{ constructor(public T v) {{}} }}"
    );
    let main = "empty e = side(); var s = same(e); var b = new Box(noop()); \
                Output.printLine(\"{isNull(e)} {isNull(noop())} {s is null} {b.v is null}\"); \
                var ys = List.map([1, 2], function(int n): empty { }); Output.printLine(\"{isNull(ys[0])}\");";
    agrees(
        &program(&["Core.List"], &types, main),
        "false false false false\nfalse\n",
    );
}

#[test]
fn a_void_call_held_as_empty() {
    let main = "empty a = noop(); empty b = early(true); empty c = Output.printLine(\"in\"); empty d = Output.print(\"x\" + \"y\\n\"); \
                Output.printLine(\"{a is null} {b is null} {c is null} {d is null} {a == b}\");";
    runs(&[], main, "in\nxy\nfalse false false false true\n");
}

#[test]
fn a_bare_return_gives_the_empty_value() {
    let types = "function g(int n): empty? { if (n == 0) { return; } return null; }";
    let main = "empty? x = g(0); empty? y = g(1); Output.printLine(\"{x is null} {y is null}\");";
    agrees(&program(&[], types, main), "false true\n");
}

#[test]
fn a_void_override_gives_the_empty_value() {
    let types = "open class D { open function m(): empty|int { return 1; } open function n(): empty { } open function o(): empty? { return null; } }
open class E extends D { open function m(): void { } open function n(): void { } open function o(): void { } }
class F extends E { function o(): void { if (this.m() is null) { return; } } }";
    let main = "D d = new E(); empty? n = d.n(); Output.printLine(\"{d.m() is int} {n is null} {d.o() is null}\"); \
                D f = new F(); Output.printLine(\"{f.o() is null} {new D().m() is int} {new D().o() is null}\");";
    agrees(
        &program(&[], types, main),
        "false false false\nfalse true true\n",
    );
}

#[test]
fn dump_and_reflection_name_it() {
    let main = "discard Debug.dump(side()); discard Debug.dump([side()]); discard Debug.dump(new Cell(null)); discard Debug.dump(new Cell(side())); \
                empty|int x = side(); Output.printLine(\"{Reflection.kind(x)} {Reflection.className(x) ?? \"-\"}\");";
    runs(
        &["Core.DebugModule.Debug", "Core.Reflection"],
        main,
        "empty\n[empty]\nCell { e: null }\nCell { e: empty }\nnull -\n",
    );
}

#[test]
fn a_void_call_as_a_statement_leaves_no_trace_in_php() {
    let main = "noop(); Output.printLine(\"x\"); match (1) { 1 => noop(), default => Output.printLine(\"y\") }; \
                () => void f = function() => noop(); f();";
    let src = program(&[], "function noop(): void { }", main);
    agrees(&src, "x\n");
    let php = phorj::cli::cmd_transpile(&src).expect("transpiles");
    assert!(
        !php.contains("__phorj_empty") && !php.contains("__PhorjEmpty"),
        "{php}"
    );
}

/// A `void` function given where a type parameter takes its result (EMPTY-THROUGH-TYPE-PARAMETER-PHP).
#[test]
fn a_void_function_whose_result_is_kept() {
    let types = format!(
        "{TYPES}\nfunction v(int n): void {{ }}\nfunction app<T>(() => T f): List<T> {{ return [f()]; }}\n\
         function appo<T>((() => T)? f): List<T> {{ if (f is null) {{ return new List<T>(); }} return [f()]; }}\n\
         class Box<T> {{ constructor(public int n) {{}} function add(() => T g): List<T> {{ return [g()]; }} }}"
    );
    let main = "discard Debug.dump(List.map([1, 2], function(int n): void { })); discard Debug.dump([1].map(v)); \
                var f = function(int n): void { }; discard Debug.dump(List.map([1], f)); \
                discard Debug.dump(List.map([1], function(int n) => v(n))); \
                discard Debug.dump(app(function(): void { })); discard Debug.dump(appo(function(): void { }));";
    agrees(
        &program(
            &["Core.List", "Core.DebugModule", "Core.DebugModule.Debug"],
            &types,
            main,
        ),
        "[empty, empty]\n[empty]\n[empty]\n[empty]\n[empty]\n[empty]\n",
    );
}

#[test]
fn a_safe_call_of_a_void_method() {
    let types = "class A { constructor(public int n) {} function m(int a, int b): void { Output.print(\"{this.n}:{a}{b};\"); } \
                 function s(): A? { return this; } }\n\
                 function make(string s, A? a): A? { Output.print(s); return a; }\n\
                 function num(int x): int { Output.print(\"n{x}\"); return x; }\nfunction va(A a): void { }";
    let main = "empty? e = make(\"A\", new A(4))?.m(num(1), num(2)); empty? g = make(\"B\", null)?.m(num(1), num(2)); \
                Output.printLine(\"{e is null} {g is null}\"); \
                A? a = new A(1); A? z = null; empty? c = a?.s()?.m(1, 2); empty? d = z?.s()?.m(1, 2); \
                Output.printLine(\"{c is null} {d is null}\"); \
                empty? u = a?.va(); empty? w = z?.va(); Output.printLine(\"{u is null} {w is null}\"); \
                a?.m(5, 6); z?.m(5, 6);";
    agrees(
        &program(&[], types, main),
        "An1n24:12;Bfalse true\n1:12;false true\nfalse true\n1:56;",
    );
}

/// The same function inside a list, a map, a tuple, a result, and on its way through a parent or a field.
#[test]
fn a_void_function_inside_a_value() {
    let types = "function v0(): void { Output.printLine(\"v0\"); }
function all<T>(List<() => T> fs): List<T> { return List.map(fs, function(() => T f): T { return f(); }); }
function byName<T>(Map<string, () => T> fs): List<T> { return [fs[\"a\"]()]; }
function second<T>((int, () => T) t): List<T> { var (n, f) = t; discard n; return [f()]; }
function made<T>(() => () => T g): List<T> { return [g()()]; }
function gives(): () => void { return v0; }
function same<T>(T t): T { return t; }
class A { constructor() {} function m(int n): void { } }
open class P<T> { public mutable (() => T)? held = null; constructor() {} open function go<U>(() => U f): List<U> { return [f()]; }
  function kept(): List<T> { var f = this.held; if (f is null) { return new List<T>(); } return [f()]; } }
class C extends P { constructor() { parent.constructor(); } function up(): int { return List.length(parent.go(v0)); } }
class N<T> { constructor(public int n) {} function ks(): int { return this.n; } }";
    let main = "discard Debug.dump(all([v0, v0])); discard Debug.dump(byName([\"a\" => v0])); \
                discard Debug.dump(second((1, v0))); discard Debug.dump(made(gives)); \
                discard Debug.dump(all([same(v0)])); Output.printLine(\"{new C().up()}\"); \
                P<void> p = new P(); p.held = v0; discard Debug.dump(p.kept()); \
                A? a = new A(); A? z = null; \
                discard Debug.dump(List.map([1], function(int n) => a?.m(n))); \
                discard Debug.dump(List.map([1], function(int n) => z?.m(n)));";
    agrees(
        &program(
            &["Core.List", "Core.DebugModule", "Core.DebugModule.Debug"],
            types,
            main,
        ),
        "v0\nv0\n[empty, empty]\nv0\n[empty]\nv0\n[empty]\nv0\n[empty]\nv0\n[empty]\nv0\n1\nv0\n[empty]\n[empty]\n[null]\n",
    );
}

#[test]
fn a_void_function_inside_an_instance_is_refused() {
    let types = "class Box<T> { constructor(public T f) {} }\n\
                 function un<T>(Box<() => T> b): List<T> { var g = b.f; return [g()]; }";
    let main = "var b = new Box(function(): void { }); Output.printLine(\"{List.length(un(b))}\");";
    crate::refused(
        &program(&["Core.List"], types, main),
        "declare it to return `empty`",
    );
}
