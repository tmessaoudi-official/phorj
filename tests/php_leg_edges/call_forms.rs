//! Forms of a call and of a hole that one leg, or the checker, used to refuse or to read differently.

use super::{agrees, faults, program};
use phorj::cli::{cmd_run, cmd_treewalk};

#[test]
fn a_method_style_call_fills_defaults_in() {
    agrees(
        &program(
            &["Core.String"],
            "function pad(string s, int n = 3, string by = \"-\"): string { return \"{s}{n}{by}\"; }",
            "Output.printLine(\"a\".pad() + \"b\".pad(4) + \"c\".pad(5, \"+\") + \"{\"1.5\".parseFloat() ?? 0.0}\");",
        ),
        "a3-b4-c5+1.5\n",
    );
}

#[test]
fn a_generic_invoke_method_is_called() {
    agrees(
        &program(
            &[],
            "interface Named { function name(): string; }
class P implements Named { constructor() {} function name(): string { return \"p\"; } }
class F { constructor() {} #[Invoke] function call<T: Named>(T t): string { return t.name(); } }
class G { constructor() {} #[Invoke] function call<T>(T t): T { return t; } }",
            "F f = new F(); G g = new G(); Output.printLine(f(new P()) + f.call(new P()) + \"{g(3) + 1}\");",
        ),
        "pp4\n",
    );
}

#[test]
fn a_fixed_list_goes_where_a_generic_list_is_asked() {
    agrees(
        &program(
            &["Core.List"],
            "function first<T>([T; 2] xs): T { return xs[0]; } function last<T>(List<T> xs): T { return xs[1]; }",
            "[int; 2] a = [4, 5]; Output.printLine(\"{first(a) + 1} {last(a) + 1} {List.length(a)} {List.reverse(a)[0]}\");",
        ),
        "5 6 2 5\n",
    );
}

#[test]
fn an_overload_on_the_empty_value_is_found() {
    agrees(
        &program(
            &[],
            "function f(int n): string { return \"int\"; } function f(empty e): string { return \"empty\"; } function g(): empty { }",
            "Output.printLine(f(3) + f(g()));",
        ),
        "intempty\n",
    );
}

#[test]
fn a_template_of_holes_alone_has_an_empty_list_of_texts() {
    agrees(
        &program(
            &["Core.List"],
            "function t(List<string> parts, List<int> xs): string { return \"{List.length(parts)}{List.length(xs)} \"; }",
            "Output.printLine(t\"a{1}b\" + t\"{1}{2}\" + t\"ab\");",
        ),
        "21 02 10 \n",
    );
}

/// The `else` of a list pattern may leave for the next turn, or leave the loop.
#[test]
fn the_else_of_a_pattern_leaves_the_loop() {
    agrees(
        &program(
            &[],
            "",
            "for (List<int> xs in [[1, 2], [3], [4, 5], [6, 7, 8]]) { var [a, b] = xs else { continue; } Output.print(\"{a + b} \"); }
for (List<int> xs in [[1, 2], [3, 4, 5], [6, 7], [8], [9, 1]]) {
  var [a, b] = xs else { if (xs[0] == 8) { break; } else { continue; } }
  try { var [c, d] = [a] else { continue; } Output.print(\"never\"); } finally { Output.print(\"{a * b} \"); }
}
Output.printLine(\"\");",
        ),
        "3 9 2 42 \n",
    );
}

/// The partial call of a pipe runs in its place: what it throws is caught there, and `?` is its own.
#[test]
fn a_pipe_with_two_holes_throws_where_it_stands() {
    agrees(
        &program(
            &["Core.Runtime.Error"],
            "class XError implements Error { constructor(public string message) {} }
function f(int a, int b): int throws XError { if (a > 5) { throw new XError(\"big\"); } return a + b; }
function g(int n): int throws XError { return (n |> f(%, %))?; }",
            "try { int r = 3 |> f(%, %); Output.print(\"{r} {g(4)} \"); int s = 9 |> f(%, %); Output.print(\"{s}\"); } catch (XError e) { Output.print(e.message); }
try { discard g(6); } catch (XError e) { Output.printLine(\" g {e.message}\"); }",
        ),
        "6 8 big g big\n",
    );
}

#[test]
fn a_type_may_be_called_enum() {
    agrees(
        &program(
            &[],
            "class Enum { constructor(public int n) {} } enum E { A, B }",
            "Enum e = new Enum(3); Output.printLine(\"{e.n} {new E.A() == new E.A()}\");",
        ),
        "3 true\n",
    );
}

/// Only the parity counts for a base of one, minus one or zero.
#[test]
fn a_huge_exponent_of_a_small_base() {
    agrees(
        &program(
            &[],
            "",
            "int big = 9223372036854775807; Output.printLine(\"{(-1) ** big} {(-1) ** (big - 1)} {1 ** big} {0 ** big} {(-1) ** 0} {0 ** 0}\");",
        ),
        "-1 1 1 0 1 1\n",
    );
    let over = program(
        &[],
        "",
        "int big = 9223372036854775807; Output.printLine(\"{2 ** big}\");",
    );
    faults(&over, "integer overflow");
}

/// An exception that passes a `finally` keeps the line it was thrown on, in every frame.
#[test]
fn a_finally_does_not_move_the_line_of_an_exception() {
    let src = program(
        &["Core.Runtime.Error"],
        "class XError implements Error { constructor(public string message) {} }
function f(int n): int {
  try {
    return 1 / n;
  } finally {
    Output.printLine(\"f\");
  }
}
function g(int n): void throws XError {
  try {
    if (n > 0) {
      throw new XError(\"m\");
    }
  } finally {
    Output.printLine(\"g\");
  }
}",
        "discard f(1);
  try {
    g(0)?;
  } finally {
    discard f(NN);
  }",
    )
    .replace("main(): void {", "main(): void throws XError {");
    for (src, line) in [
        (src.replace("NN", "0"), "at 9: division by zero"),
        (
            src.replace("NN", "1").replace("g(0)?", "g(1)?"),
            "at 17: uncaught exception `XError`: m",
        ),
    ] {
        let (walker, vm) = (cmd_treewalk(&src), cmd_run(&src));
        let (walker, vm) = (walker.expect_err("tree-walker"), vm.expect_err("VM"));
        assert_eq!(walker, vm);
        assert!(vm.contains(line), "{vm}");
    }
}

/// A generic `#[Invoke]` method beside others takes the arguments none of them does.
#[test]
fn a_generic_invoke_method_stands_beside_others() {
    agrees(
        &program(
            &[],
            "interface Named { function name(): string; }
class P implements Named { constructor() {} function name(): string { return \"p\"; } }
class F { constructor() {} #[Invoke] function any<T>(T t): string { return \"any\"; } #[Invoke] function two(int a, int b): string { return \"two\"; } }
class G { constructor() {} #[Invoke] function named<T: Named>(T t): string { return t.name(); } #[Invoke] function one(int a): string { return \"int\"; } }",
            "F f = new F(); G g = new G(); Output.printLine(f(3) + f(3, 4) + f(\"x\") + g(3) + g(new P()));",
        ),
        "anytwoanyintp\n",
    );
}

/// A route table and an imported variant are found in the hole of a template too.
#[test]
fn a_hole_of_a_template_is_walked_like_any_expression() {
    agrees(
        &program(
            &["Core.Html", "Core.Http", "Core.Http.Request", "Core.Http.Response", "Core.Option", "Core.Option.Some"],
            "#[Http.Route(\"GET\", \"/\")] function home(Request q): Response { return Response.text(200, \"home\"); }
function status(Http.Router r): int { if (var q = Request.parse(b\"GET / HTTP/1.1\\x0d\\x0aHost: x\\x0d\\x0a\\x0d\\x0a\")) { return r.handle(q).status; } return 0; }
function show(Option<int> o): string { return match (o) { Some(n) => \"some {n}\", Option.None() => \"none\" }; }",
            "Output.printLine(Html.render(html\"<p>{status(Http.autoRouter())} {show(new Some(3))}</p>\"));",
        ),
        "<p>200 some 3</p>\n",
    );
}
