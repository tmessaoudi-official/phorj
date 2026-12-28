//! A `catch` block is entered from every throw in its `try`, with the locals as they are at the throw,
//! not as they were when the `try` began. Compiled code reads a local by the kind it has there, so a
//! kind taken from the start of the `try` reads one kind of word as another.

use super::*;

/// Runs `bench(n)` for each of `calls` with the JIT and on the oracle: the same output. `native`: every
/// native call also ran to its end (when `bench` is left to the VM, a throw out of a native `chk` is a
/// repeated run of its own).
pub(super) fn throws_like_the_oracle(functions: &str, calls: &[usize], native: bool) {
    let shown: Vec<String> = calls.iter().map(|n| format!("{{bench({n})}}")).collect();
    let src = format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         import Core.Output;\nimport Core.List;\nimport Core.String;\nimport Core.Error;\n\
         class BadError implements Error {{ constructor(public string message) {{}} }}\n\
         function chk(int n): int throws BadError {{ if (n % 3 == 0) {{ throw new BadError(\"bad\"); }} return n; }}\n\
         {functions}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{}\"); }}",
        shown.join(" ")
    );
    let program = compile_source(&src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let out = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("native run ok");
    assert_eq!(out, crate::cli::cmd_treewalk(&src).expect("oracle runs"));
    if native {
        assert_eq!(cache.borrow().redos, 0, "the native run was repeated");
        assert_eq!(
            cache.borrow().hits,
            calls.len() as u64,
            "bench must run natively"
        );
    }
}

#[test]
fn a_list_filled_inside_the_try_is_read_as_what_it_is_in_the_catch() {
    throws_like_the_oracle(
        "function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { mutable List<int> t = new List<int>();\n\
         try { t = [i, 5, 9]; acc = acc + chk(i); t = new List<int>(); }\n\
         catch (BadError e) { acc = acc + t[1] + List.length(t); } i = i + 1; } return acc; }",
        &[1, 4, 40],
        false,
    );
}

#[test]
fn a_parameter_passed_on_inside_the_try_is_freed_once() {
    throws_like_the_oracle(
        "function take(string s): int { return String.length(s); }\n\
         function g(string p, int n): int { try { int r = take(p); return r + chk(n); } catch (BadError e) { return 1; } }\n\
         function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { acc = acc + g(\"k{i}\", i); string a = \"aaaa{i}\"; string b = \"b{i}\";\n\
         acc = acc + String.length(a) * 100 + String.length(b); i = i + 1; } return acc; }",
        &[3, 30, 300],
        true,
    );
}

#[test]
fn a_function_value_replaced_inside_the_try_is_the_one_the_catch_calls() {
    throws_like_the_oracle(
        "function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { mutable (int) => int f = function(int x): int => x + 1;\n\
         try { f = function(int x): int => x * 100; acc = acc + chk(i); f = function(int x): int => x + 1; }\n\
         catch (BadError e) { acc = acc + f(7); } i = i + 1; } return acc; }",
        &[1, 40],
        false,
    );
}

#[test]
fn a_throw_from_an_inner_try_reaches_the_outer_catch_with_the_locals_of_that_moment() {
    throws_like_the_oracle(
        "function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { mutable List<int> t = new List<int>();\n\
         try { try { acc = acc + chk(i); } catch (BadError a) { t = [i, 5, 9]; acc = acc + chk(i); t = new List<int>(); } }\n\
         catch (BadError e) { acc = acc + t[1] + List.length(t); } i = i + 1; } return acc; }",
        &[1, 40],
        false,
    );
}

#[test]
fn a_throw_written_in_the_try_itself_carries_the_locals_of_that_moment() {
    throws_like_the_oracle(
        "function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { mutable List<int> t = new List<int>();\n\
         \n\
         try { BadError x = new BadError(\"here\"); t = [i, 5, 9]; if (i % 2 == 0) { throw x; } t = new List<int>(); }\n\
         catch (BadError e) { acc = acc + t[1] + List.length(t); } i = i + 1; } return acc; }",
        &[1, 40],
        false,
    );
}

/// One round that throws a `NumError` as `body` does, catches it, and builds two more: a thrown value
/// freed on its way out is what the first of them is written over.
fn thrown_value_is_whole(body: &str, native: bool) {
    throws_like_the_oracle(
        &format!(
            "class NumError implements Error {{ constructor(public string message, public int n) {{}} }}\n\
             function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
             while (i < iters) {{ {body}\n\
             catch (NumError e) {{ NumError f = new NumError(\"yy\", 5000); NumError g = new NumError(\"yyy\", 70000);\n\
             acc = acc + e.n + String.length(e.message) * 100 + f.n + g.n; }} i = i + 1; }} return acc; }}"
        ),
        &[1, 3, 300],
        native,
    );
}

#[test]
fn a_caught_value_thrown_again_is_whole_in_the_outer_catch() {
    thrown_value_is_whole(
        "try { try { throw new NumError(\"message\", i); } catch (NumError a) { throw a; } }",
        true,
    );
}

#[test]
fn a_local_exception_thrown_inside_the_try_is_whole_in_the_catch() {
    thrown_value_is_whole(
        "try { NumError x = new NumError(\"message\", i); throw x; }",
        true,
    );
}

#[test]
fn an_exception_thrown_out_of_the_function_is_whole_in_the_callers_catch() {
    throws_like_the_oracle(
        "class NumError implements Error { constructor(public string message, public int n) {} }\n\
         function bad(int i): int throws NumError { NumError x = new NumError(\"message\", i); if (i >= 0) { throw x; } return i; }\n\
         function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { try { acc = acc + bad(i); }\n\
         catch (NumError e) { NumError f = new NumError(\"yy\", 5000); acc = acc + e.n + f.n + String.length(e.message); } i = i + 1; } return acc; }",
        &[1, 3, 300],
        true,
    );
}

#[test]
fn an_exception_that_outlives_the_try_is_not_given_away() {
    thrown_value_is_whole(
        "NumError x = new NumError(\"message\", i); try { if (i % 2 == 0) { throw x; } acc = acc + 1; }",
        false,
    );
}

#[test]
fn a_local_that_keeps_its_kind_inside_the_try_stays_native() {
    throws_like_the_oracle(
        "function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { mutable string s = \"a\"; mutable List<int> t = [i];\n\
         try { s = \"bb{i}\"; t = [i, 5, 9]; acc = acc + chk(i); s = \"c\"; }\n\
         catch (BadError e) { acc = acc + t[1] + String.length(s); }\n\
         string z = \"zzzz{i}\"; acc = acc + String.length(s) * 10 + String.length(z); i = i + 1; } return acc; }",
        &[1, 40, 300],
        true,
    );
}

/// The lines after an early `return`, `break` or `continue` are still inside the `try`.
#[test]
fn a_throw_after_an_early_exit_reaches_its_own_catch() {
    throws_like_the_oracle(
        "function g(int n): int { try { if (n == 1) { return 7; } return chk(n); } catch (BadError e) { return 1000; } }\n\
         function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { try { acc = acc + g(i) + chk(1); } catch (BadError e) { acc = acc + 1; } i = i + 1; } return acc; }",
        &[1, 4, 300],
        true,
    );
    for way in ["break", "continue"] {
        throws_like_the_oracle(
            &format!(
                "function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
                 try {{ while (i < iters) {{ i = i + 1; try {{ if (i == 50) {{ {way}; }} acc = acc + chk(i); }}\n\
                 catch (BadError a) {{ acc = acc + 1000; }} }} }} catch (BadError e) {{ acc = acc + 1000000; }} return acc; }}"
            ),
            &[1, 4, 300],
            true,
        );
    }
}

#[test]
fn a_string_whose_assignment_throws_keeps_its_old_value() {
    throws_like_the_oracle(
        "function nam(int n): string throws BadError { if (n % 3 == 0) { throw new BadError(\"bad\"); } return \"x\"; }\n\
         function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { mutable string s = \"q{i}\";\n\
         try { s = s + \"abc\" + nam(i); } catch (BadError e) { acc = acc + 1000; }\n\
         try { s = s + \"p{i}\" + \"z\" + nam(i + 1) + \"k\"; } catch (BadError e) { acc = acc + 1000; }\n\
         acc = acc + String.length(s); i = i + 1; } return acc; }",
        &[1, 4, 300],
        true,
    );
}

#[test]
fn an_object_that_throws_itself_still_has_its_fields() {
    throws_like_the_oracle(
        "class NumError implements Error { constructor(public string message, public int n) {}\n\
         function raise(): int throws NumError { if (String.length(this.message) > 0) { throw this; } return 1; } }\n\
         function bench(int iters): int { mutable int acc = 0; mutable int i = 0;\n\
         while (i < iters) { try { acc = acc + new NumError(\"mm{i}\", i).raise(); }\n\
         catch (NumError e) { NumError f = new NumError(\"other{i}\", 9); acc = acc + String.length(e.message) + e.n + f.n; } i = i + 1; } return acc; }",
        &[1, 4, 300],
        true,
    );
}

/// A field is moved out of an object that is dying anyway, unless something else can still read it.
#[test]
fn an_object_with_a_second_name_keeps_its_fields() {
    let class = |methods: &str, body: &str| {
        format!(
            "class NumError implements Error {{ constructor(public string message, public int n) {{}}\n{methods} }}\n\
             function bench(int iters): int {{ mutable int acc = 0; mutable int i = 0;\n\
             while (i < iters) {{ {body} string o = \"other{{i}}\"; acc = acc + String.length(o); i = i + 1; }} return acc; }}"
        )
    };
    for methods in [
        "function f(int k): int { NumError x = this; string m = this.message;\n\
         try { return chk(k) + String.length(m); } catch (BadError e) { return String.length(x.message) * 1000; } }",
        "function f(int k): int { NumError x = this; string m = this.message; return String.length(m) + String.length(x.message); }",
        "function g(): int { NumError x = this; return String.length(x.message); }\n\
         function f(int k): int { string m = this.message; return String.length(m) + this.g(); }",
    ] {
        let src = class(methods, "acc = acc + new NumError(\"mm{i}\", i).f(i);");
        throws_like_the_oracle(&src, &[1, 4, 300], false);
    }
}
