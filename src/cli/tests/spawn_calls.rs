//! `spawn` of every form of call starts a task (SPAWN-METHOD-RUNS-INLINE): the receiver and the
//! arguments run in the spawning task, the call itself later, on both engines. PHP has no leg here
//! (Invariant 14). The programs that only run when the call waits are the ones that prove it.
#![cfg(feature = "green")]

use crate::cli::{cmd_run, cmd_treewalk};

const HEAD: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; \
    import Core.Output;\n";

/// `decls` and a `main` of `body`, run on both engines, which must agree.
fn both(decls: &str, body: &str) -> Result<String, String> {
    let src = format!(
        "{HEAD}{decls}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n"
    );
    let vm = cmd_run(&src);
    let tree = cmd_treewalk(&src);
    assert_eq!(vm, tree, "the engines disagree on:\n{src}");
    vm
}

fn prints(decls: &str, body: &str, want: &str) {
    assert_eq!(both(decls, body).as_deref(), Ok(want), "{decls}\n{body}");
}

const W: &str = "class W { constructor(public int k) {}
    function take(Channel<int> c): int { return c.receive() * this.k; }
    function over(Channel<int> c, int n): int { return c.receive() + n; }
    function over(Channel<int> c, string s): int { return c.receive() + 100; }
    static function fixed(Channel<int> c): int { return c.receive() + 1; }
    static function pick(Channel<int> c, int n): int { return c.receive() + n; }
    static function pick(Channel<int> c, string s): int { return c.receive() + 200; }
}";

/// Each form waits for a value the spawning task sends after the `spawn`.
#[test]
fn a_spawned_call_of_any_form_waits_for_a_later_send() {
    for (spawned, want) in [
        ("spawn w.take(ch)", "42"),
        ("spawn w.over(ch, 5)", "19"),
        ("spawn w.over(ch, \"x\")", "114"),
        ("spawn W.fixed(ch)", "15"),
        ("spawn W.pick(ch, 6)", "20"),
        ("spawn W.pick(ch, \"x\")", "214"),
        ("spawn f()", "17"),
        ("spawn fs[0]()", "18"),
        ("spawn mk(ch)()", "19"),
        ("spawn ch.receive()", "14"),
        ("spawn many(ch, 1)", "15"),
        ("spawn many(ch, \"x\")", "314"),
        ("spawn made(3).take(ch)", "42"),
    ] {
        let decls = format!(
            "{W}
            function mk(Channel<int> c): () => int {{ return function() => c.receive() + 5; }}
            function made(int k): W {{ return new W(k); }}
            function many(Channel<int> c, int n): int {{ return c.receive() + n; }}
            function many(Channel<int> c, string s): int {{ return c.receive() + 300; }}"
        );
        let body = format!(
            "Channel<int> ch = Channel.create(); W w = new W(3);
            () => int f = function() => ch.receive() + 3;
            List<() => int> fs = [function() => ch.receive() + 4];
            Task<int> t = {spawned};
            ch.send(14); Output.printLine(\"{{t.join()}}\");"
        );
        prints(&decls, &body, &format!("{want}\n"));
    }
}

/// `this.m()`, an overload set through `this`, and `parent.m()` from a method and from a lambda in it.
#[test]
fn a_spawned_this_or_parent_call_is_deferred_too() {
    let decls = "open class B { constructor(public int k) {}
        open function g(Channel<int> c): int { return c.receive() + this.k; } }
    class A extends B { constructor(int k) { parent.constructor(k); }
        function g(Channel<int> c): int { return 0 - 1; }
        function up(Channel<int> c): Task<int> { return spawn parent.g(c); }
        function own(Channel<int> c): Task<int> { return spawn this.add(c, 2); }
        function add(Channel<int> c, int n): int { return c.receive() * n; }
        function late(Channel<int> c): () => Task<int> { return function() => spawn parent.g(c); } }";
    prints(
        decls,
        "Channel<int> c = Channel.create(); A a = new A(5);
        Task<int> t = a.up(c); Task<int> u = a.own(c); Task<int> v = a.late(c)();
        c.send(1); c.send(2); c.send(3); Output.printLine(\"{t.join()} {u.join()} {v.join()}\");",
        "6 4 8\n",
    );
}

/// The receiver and the arguments run at the `spawn`, as written, before the next statement; the
/// body runs when the spawning task first waits. A variable the task does not see changes no more.
#[test]
fn the_operands_run_at_the_spawn_and_the_body_later() {
    let decls = "class A { constructor(public mutable int k) {}
        function g(int a, int b = 5): int { Output.printLine(\"body {a} {b} {this.k}\"); return a * 10 + b; } }
    function e(int n): int { Output.printLine(\"arg {n}\"); return n; }
    function r(A a): A { Output.printLine(\"receiver\"); return a; }";
    prints(
        decls,
        "mutable A a = new A(1);
        Task<int> t = spawn r(a).g(b: e(2), a: e(1));
        Task<int> u = spawn a.g(3);
        a.k = 9; a = new A(0);
        Output.printLine(\"after\"); Output.printLine(\"{t.join()} {u.join()} {a.k}\");",
        "receiver\narg 2\narg 1\nafter\nbody 1 2 9\nbody 3 5 9\n12 35 0\n",
    );
}

/// `?.` on `null` runs neither the arguments nor the call; the task ends with `null`.
#[test]
fn a_spawned_safe_call_on_null_runs_nothing() {
    let decls = "class A { constructor(public int k) {}
        function g(int n): int { Output.printLine(\"g\"); return n * this.k; } }
    function e(int n): int { Output.printLine(\"e{n}\"); return n; }
    function none(): A? { return null; } function some(): A? { return new A(4); }";
    prints(
        decls,
        "Task<int?> t = spawn none()?.g(e(2)); Task<int?> u = spawn some()?.g(e(3));
        Output.printLine(\"after\"); Output.printLine(\"{t.join() ?? 9} {u.join() ?? 9}\");",
        "e3\nafter\ng\n9 12\n",
    );
}

/// `?.` on a `Channel?` or a `Task?` gives an optional: `null` used to reach a plain `int`, and the VM
/// faulted on a receiver that was there.
#[test]
fn a_safe_call_on_a_channel_or_a_task_is_optional() {
    let decls = "function one(): int { return 1; }
        function ch(bool b): Channel<int>? { if (!b) { return null; }
            Channel<int> c = Channel.create(); c.send(3); return c; }
        function task(bool b): Task<int>? { if (!b) { return null; } return spawn one(); }";
    prints(
        decls,
        "ch(false)?.send(1);
        Task<int?> t = spawn ch(true)?.receive(); Task<int?> u = spawn task(false)?.join();
        int n = (ch(true)?.receive() ?? 5) + (task(true)?.join() ?? 5) + (ch(false)?.receive() ?? 5);
        Output.printLine(\"{n} {t.join() ?? 9} {u.join() ?? 9}\");",
        "9 3 9\n",
    );
    for call in ["ch(false)?.receive()", "task(false)?.join()"] {
        let err = both(
            decls,
            &format!("int n = {call}; Output.printLine(\"{{n}}\");"),
        )
        .unwrap_err();
        assert!(err.contains("cannot use `int?`"), "{err}");
    }
}

/// A native, one through UFCS, one that calls a closure, and a task joined by a task.
#[test]
fn a_spawned_native_or_join_gives_its_result() {
    prints(
        "import Core.String; import Core.List;
        function one(Channel<int> c): int { return c.receive(); }",
        "string s = \"abcd\"; Channel<int> c = Channel.create(); Task<int> a = spawn one(c);
        Task<int> j = spawn a.join(); Task<int> n = spawn String.length(\"abc\");
        Task<int> m = spawn s.length();
        Task<List<int>> l = spawn List.map([1, 2], function(int x) => x + c.receive());
        c.send(7); c.send(10); c.send(20);
        Output.printLine(\"{j.join()} {n.join()} {m.join()} {l.join()[1]}\");",
        "7 3 4 22\n",
    );
}

/// A fault in a spawned method ends the program at the `join`, not at the `spawn`; the call-depth
/// limit is that of a spawned free function; `#[UncheckedOverflow]` holds inside a task.
#[test]
fn a_spawned_method_faults_and_recurses_as_a_function_does() {
    let faulting = both(
        "class A { constructor() {} function bad(int n): int { return 1 / n; } }",
        "A a = new A(); Task<int> t = spawn a.bad(0); Output.printLine(\"{t.join()}\");",
    );
    assert!(faulting.is_err(), "{faulting:?}");
    let deep = "class A { constructor() {} function down(int n): int { if (n == 0) { return 0; } return this.down(n - 1) + 1; } }
        function down(int n): int { if (n == 0) { return 0; } return down(n - 1) + 1; }";
    for spawned in ["spawn down", "spawn a.down"] {
        let body = |n: u32| {
            format!(
                "A a = new A(); Task<int> t = {spawned}({n}); Output.printLine(\"{{t.join()}}\");"
            )
        };
        prints(deep, &body(4095), "4095\n");
        let past = both(deep, &body(4096)).unwrap_err();
        assert!(past.contains("stack overflow"), "{past}");
    }
    prints(
        "import Core.Runtime.Integer.UncheckedOverflow;
        #[UncheckedOverflow] function wrap(int n): int { return n + 9223372036854775807; }",
        "Task<int> t = spawn wrap(1); Output.printLine(\"{t.join()}\");",
        "-9223372036854775808\n",
    );
}

/// Off the scheduler (`phg test`, `phg serve`, the playground) the call runs at the `spawn`. The
/// function the compiler makes for it is no call of the program's: the trace does not show it.
#[test]
fn an_eager_spawn_shows_no_frame_of_its_own() {
    let src = format!(
        "{HEAD}class A {{ constructor() {{}}
        function bad(int n): int {{
            return 1 / n;
        }} }}
        #[Entry(kind: EntryKind.Cli)] function main(): void {{
            A a = new A();
            Task<int> t = spawn a.bad(0);
            Output.printLine(\"{{t.join()}}\");
        }}"
    );
    let program = crate::cli::parse_checked_program(&src).unwrap();
    let bytecode = crate::compiler::compile(&program).unwrap();
    assert!(bytecode.functions.iter().any(|f| f.name == "<spawn>"));
    let at = |d: crate::diagnostic::Diagnostic| -> Vec<(String, u32)> {
        d.frames.into_iter().map(|f| (f.function, f.line)).collect()
    };
    let vm = at(crate::vm::Vm::new(&bytecode).run().unwrap_err());
    let tree = at(crate::interpreter::interpret(&program).unwrap_err());
    assert_eq!(vm, [("A::bad".to_string(), 4), ("main".to_string(), 8)]);
    assert_eq!(vm, tree);
}

/// An error that an initializer's spawned call ended in is the program's to join, also where an unchecked `main` has the
/// initializers run before it. It is reported when the program is over and nothing did.
#[test]
fn an_initializer_may_leave_a_spawned_error_to_main() {
    let head = "import Core.Runtime.Integer.UncheckedOverflow;
        class BadError implements Error { constructor(public string message) {} }
        function bad(): int throws BadError { throw new BadError(\"b\"); }
        function kick(): () => int {
            Task<int> t = spawn bad();
            return function(): int { try { return t.join(); } catch (BadError e) { return 9; } };
        }
        class Kept { static () => int late = kick(); }";
    for attr in ["", "#[UncheckedOverflow] "] {
        for (body, joined) in [
            (
                "() => int late = Kept.late; Output.printLine(\"{late()}\");",
                true,
            ),
            ("Output.printLine(\"9\");", false),
        ] {
            let src = format!(
                "{HEAD}{head}\n#[Entry(kind: EntryKind.Cli)] {attr}function main(): void {{\n{body}\n}}\n"
            );
            let src = match attr {
                "" => src.replace("import Core.Runtime.Integer.UncheckedOverflow;", ""),
                _ => src,
            };
            let program = crate::cli::parse_checked_program(&src).unwrap();
            let bytecode = crate::compiler::compile(&program).unwrap();
            let vm = crate::vm::Vm::new(&bytecode).run().map_err(|d| d.message);
            let tree = crate::interpreter::interpret(&program).map_err(|d| d.message);
            assert_eq!(vm, tree, "{src}");
            assert_eq!(vm.is_ok(), joined, "{vm:?}\n{src}");
        }
    }
}
