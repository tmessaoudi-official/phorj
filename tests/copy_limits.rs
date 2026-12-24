//! Programs whose parts multiply: a short text that would make the compiler write gigabytes is refused, and a
//! program near the limit still runs (INHERIT-SIZE, DEFAULT-SIZE, COMPILE-SIZE).

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

fn program(decls: &str, body: &str) -> String {
    format!(
        "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n{decls}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} Output.printLine(\"ok\"); }}\n"
    )
}

fn many(n: usize, one: impl Fn(usize) -> String) -> String {
    (0..n).map(one).collect()
}

/// Every verb gives this code, before it builds anything of that size.
fn refused(src: &str, code: &str) {
    for (verb, ends) in [
        ("check", cmd_check(src)),
        ("run", cmd_run(src)),
        ("treewalk", cmd_treewalk(src)),
        ("transpile", cmd_transpile(src)),
    ] {
        let why = ends.expect_err(verb);
        assert!(why.contains(code), "{verb}: {}", &why[..why.len().min(400)]);
        assert_eq!(why.matches(code).count(), 1, "{verb}: said once");
    }
}

#[test]
fn what_types_take_from_others_is_bounded() {
    let methods = |n| many(n, |i| format!("function m{i}(): int {{ return 1; }} "));
    let heirs = |n| many(n, |i| format!("class B{i} extends A {{}}\n"));
    let wide = |of: &str, n| format!("open class A {{ {of} }}\n{}", heirs(n));
    let by_class = |n, k| wide(&format!("constructor() {{}} {}", methods(n)), k);
    let by_constructor = wide(
        &format!(
            "constructor({}int z) {{}}",
            many(2_000, |i| format!("public int f{i}, "))
        ),
        2_000,
    );
    let by_trait = format!(
        "trait T {{ {} }}\n{}",
        methods(2_000),
        many(2_000, |i| format!(
            "class B{i} {{ use T; constructor() {{}} }}\n"
        ))
    );
    let by_interface = format!(
        "interface A {{ {} }}\n{}",
        many(2_000, |i| format!("function m{i}(): int; ")),
        many(2_000, |i| format!("interface B{i} extends A {{}}\n"))
    );
    // Each class adds one member to all it takes.
    let chain = format!(
        "open class C0 {{ constructor() {{}} }}\n{}",
        many(1_500, |i| format!(
            "open class C{} extends C{i} {{ function n{i}(): int {{ return 1; }} }}\n",
            i + 1
        ))
    );
    // Every diamond doubles the times the first constructor runs.
    let diamonds = |first: &str, n: usize| {
        format!(
            "open class J0 {{ {first} }}\n{}",
            many(n, |i| {
                format!(
                "open class X{i} extends J{i} {{}}\nopen class Y{i} extends J{i} {{}}\nopen class J{} extends X{i}, Y{i} {{}}\n",
                i + 1
            )
            })
        )
    };
    // A class with one parent runs all that parent runs, body included.
    let heirs_of = |top: usize| many(200, |i| format!("class K{i} extends J{top} {{}}\n"));
    let below = format!("{}{}", diamonds("constructor(int a) {}", 13), heirs_of(13));
    let long = format!(
        "constructor() {{ mutable int x = 0; {} }}",
        "x = x + 1; ".repeat(2_000)
    );
    for decls in [
        diamonds("constructor() {}", 40),
        below,
        diamonds(&long, 9),
        by_class(2_000, 2_000),
        by_constructor,
        by_trait,
        by_interface,
        chain,
    ] {
        refused(&program(&decls, ""), "E-INHERIT-SIZE");
    }
    let src = program(
        &by_class(100, 300),
        "Output.printLine(\"{new B7().m99()}\");",
    );
    assert_eq!(cmd_run(&src).unwrap(), "1\nok\n");
    for (first, n) in [
        ("function m(): int { return 1; }", 40),
        ("constructor() {} function m(): int { return 1; }", 10),
    ] {
        let use_it = format!("Output.printLine(\"{{new J{n}().m()}}\");");
        let src = program(&diamonds(first, n), &use_it);
        assert_eq!(cmd_run(&src).unwrap(), "1\nok\n");
        assert_eq!(phorj::cli::cmd_treewalk(&src).unwrap(), "1\nok\n");
        assert!(phorj::cli::cmd_transpile(&src).is_ok());
    }
    assert!(phorj::cli::cmd_explain("E-INHERIT-SIZE").is_ok());
    // The passes before the checker list the constructors too.
    let wired = format!(
        "import Core.DependencyInjection.Injectable;\nimport Core.DependencyInjection.inject;\n\
         #[Injectable] class D {{ constructor() {{}} }}\n{}#[Injectable] class T extends J40 {{}}\n",
        diamonds("constructor(D d) {}", 40)
    );
    refused(&program(&wired, "discard inject<T>();"), "E-INHERIT-SIZE");
}

#[test]
fn the_defaults_calls_leave_out_are_bounded() {
    let calls = |n: usize| "f(); ".repeat(n);
    let wide = format!(
        "function f({}int z = 1): void {{}}",
        many(2_000, |i| format!("int a{i} = 1, "))
    );
    let long = format!(
        "function f(string a = \"{}\"): void {{}}",
        "x".repeat(100_000)
    );
    let made = format!(
        "class C {{ constructor(string a = \"{}\") {{}} }}\nfunction f(): void {{}}",
        "x".repeat(100_000)
    );
    let generic = format!(
        "class G<T> {{ constructor(T t) {{}} function f(string a = \"{}\"): void {{}} }}",
        "x".repeat(100_000)
    );
    let named = format!(
        "function f(int n, string a = \"{}\", int b = 1): void {{}}",
        "x".repeat(100_000)
    );
    for (decls, body) in [
        (&wide, calls(2_000)),
        (&long, calls(2_000)),
        (&made, "discard new C(); ".repeat(2_000)),
        (&generic, "new G(1).f(); ".repeat(2_000)),
        (&named, "f(n: 1, b: 2); ".repeat(2_000)),
    ] {
        refused(&program(decls, &body), "E-DEFAULT-SIZE");
    }
    let src = program(&long, &calls(100));
    assert_eq!(cmd_run(&src).unwrap(), "ok\n");
    assert!(phorj::cli::cmd_explain("E-DEFAULT-SIZE").is_ok());
}

/// A refused default is not kept: a call would copy a list of any length before the refusal is shown.
#[test]
fn a_default_that_is_no_literal_is_refused_once() {
    let decls = format!(
        "function f(List<int> a = [{}1]): void {{}}",
        "1,".repeat(20_000)
    );
    refused(
        &program(&decls, &"f(); ".repeat(3_000)),
        "E-DEFAULT-PARAM-EXPR",
    );
}

/// The releases of a `using`, and the locals a `break` leaves, are written once per way out: the source holds
/// 22 KB and the code would hold gigabytes.
#[test]
fn the_instructions_of_a_program_are_bounded() {
    let decls = "import Core.ClosableModule;\nimport Core.ClosableModule.Closable;\n\
                 class H implements Closable { constructor(public int t) {} function close(): void { } }";
    let using = |depth: usize, breaks: usize| {
        format!(
            "mutable int b = 0; while (b < 1) {{ b = b + 1; {}{}{} }}",
            many(depth, |i| format!("using (H h{i} = new H(1)) {{ ")),
            "if (b == 5) { break; } ".repeat(breaks),
            "}".repeat(depth)
        )
    };
    let body = format!(
        "int z = 0; try {{ {} }} finally {{ {} }}",
        "if (z == 9) { return; } ".repeat(110),
        using(200, 600)
    );
    let why = cmd_run(&program(decls, &body)).unwrap_err();
    assert!(why.contains("more than 10000000 instructions"), "{why}");
    let few = program(decls, &using(20, 50));
    assert_eq!(cmd_run(&few).unwrap(), "ok\n");
    assert_eq!(cmd_treewalk(&few).unwrap(), "ok\n");
}

/// Each return looked at every live `try` of the callers, so this took 12 s; and the tree-walker copied the
/// body of a `using` at each run, gigabytes at this depth.
#[test]
fn many_live_guards_in_a_deep_recursion() {
    let decls = format!(
        "import Core.ClosableModule;\nimport Core.ClosableModule.Closable;\n\
         class H implements Closable {{ constructor() {{}} function close(): void {{ }} }}\n\
         function t(int n): int {{ if (n == 0) {{ return 0; }} {}return t(n - 1);{} }}\n\
         function u(int n): int {{ if (n == 0) {{ return 0; }} {}return u(n - 1);{} }}",
        "try { ".repeat(50),
        " } finally { }".repeat(50),
        many(100, |i| format!("using (H h{i} = new H()) {{ ")),
        " }".repeat(100)
    );
    let src = program(&decls, "discard t(4000); discard u(300);");
    let started = std::time::Instant::now();
    assert_eq!(cmd_run(&src).unwrap(), "ok\n");
    let shallow = program(&decls, "discard t(40); discard u(40);");
    assert_eq!(cmd_treewalk(&shallow).unwrap(), "ok\n");
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
}

/// A `try` ends with the call it stands in, however the call returns.
#[test]
fn a_guard_ends_with_its_call() {
    let decls = "import Core.List;
class BoomError implements Error { constructor(public string message) {} }
function boom(): int throws BoomError { throw new BoomError(\"late\"); }
function f(bool b): int { try { if (b) { return 1; } return boom(); } catch (BoomError e) { Output.printLine(\"callee\"); } return 3; }
function g(): int throws BoomError { discard f(true); discard List.map([1, 2], function(int n) => f(true)); return boom()?; }";
    let src = program(
        decls,
        "try { discard g(); } catch (BoomError e) { Output.printLine(\"caller {e.message}\"); }",
    );
    assert_eq!(cmd_run(&src).unwrap(), "caller late\nok\n");
    assert_eq!(cmd_treewalk(&src).unwrap(), "caller late\nok\n");
}
