//! A checked error of a spawned call belongs to its task (DEC-862): `join` throws it again, so it is
//! handled there and not at the `spawn`; one that nothing joins is reported when the program ends.
#![cfg(feature = "green")]

use crate::cli::{cmd_run, cmd_treewalk};

const DECLS: &str = "class BadError implements Error { constructor(public string message) {} }
class OtherError implements Error { constructor(public string message) {} }
function bad(int n): int throws BadError { Output.printLine(\"bad {n}\"); if (n > 0) { throw new BadError(\"b{n}\"); } return 7; }
function other(): int throws OtherError { throw new OtherError(\"o\"); }
function fine(): int { return 1; }";

fn source(decls: &str, body: &str) -> String {
    format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.List;
{DECLS}\n{decls}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n"
    )
}

fn both(decls: &str, body: &str) -> Result<String, String> {
    let src = source(decls, body);
    let vm = cmd_run(&src);
    assert_eq!(vm, cmd_treewalk(&src), "the engines disagree on:\n{src}");
    vm
}

#[test]
fn a_join_throws_the_error_of_its_task() {
    for (label, body, want) in [
        (
            "caught at the join",
            "Task<int> t = spawn bad(1); Output.printLine(\"after\");
            try { int n = t.join(); Output.printLine(\"{n}\"); } catch (BadError e) { Output.printLine(e.message); }",
            "after\nbad 1\nb1\n",
        ),
        (
            "no error",
            "Task<int> t = spawn bad(0); try { Output.printLine(\"{t.join() + 1}\"); } catch (BadError e) {}",
            "bad 0\n8\n",
        ),
        (
            "every join of it",
            "var t = spawn bad(2);
            for (int i in 0..2) { try { discard t.join(); } catch (BadError e) { Output.printLine(\"{i} {e.message}\"); } }",
            "bad 2\n0 b2\n1 b2\n",
        ),
        (
            "a list of tasks",
            "var ts = [spawn bad(0), spawn bad(3)];
            for (Task<int> t in ts) { try { Output.printLine(\"{t.join()}\"); } catch (BadError e) { Output.printLine(e.message); } }",
            "bad 0\nbad 3\n7\nb3\n",
        ),
        (
            "a task that joins a task",
            "Task<int> t = spawn bad(4); Task<int> u = spawn t.join();
            try { discard u.join(); } catch (BadError e) { Output.printLine(e.message); }",
            "bad 4\nb4\n",
        ),
        (
            "propagated",
            "try { discard run(); } catch (BadError e) { Output.printLine(\"run {e.message}\"); }",
            "bad 5\nrun b5\n",
        ),
    ] {
        let decls = "function run(): int throws BadError { Task<int> t = spawn bad(5); return t.join()?; }";
        assert_eq!(both(decls, body).as_deref(), Ok(want), "{label}");
    }
}

/// The error is not lost: the program fails when it ends, after everything else has run, and a task
/// left waiting for the one that threw is not reported as a deadlock.
#[test]
fn an_error_nothing_joins_ends_the_program() {
    let err = both(
        "",
        "discard spawn bad(1); Task<int> f = spawn fine(); Output.printLine(\"{f.join()}\");",
    )
    .unwrap_err();
    assert!(err.contains("uncaught exception `BadError`"), "{err}");
    let err = both(
        "function feed(Channel<int> c): int throws BadError { c.send(bad(1)?); return 1; }",
        "Channel<int> c = Channel.create(); var t = spawn feed(c); Output.printLine(\"{c.receive()}\");",
    )
    .unwrap_err();
    assert!(err.contains("uncaught exception `BadError`"), "{err}");
}

/// Without a scheduler (`phg test`, `phg serve`) the call runs at the `spawn`; its error still waits.
#[test]
fn an_eager_spawn_keeps_the_error_for_the_join() {
    let body = "Task<int> t = spawn bad(1); Output.printLine(\"after\");
        try { discard t.join(); } catch (BadError e) { Output.printLine(e.message); }";
    for (body, want) in [
        (body, Ok("bad 1\nafter\nb1\n")),
        (
            "discard spawn bad(1); Output.printLine(\"end\");",
            Err("uncaught exception `BadError`: b1"),
        ),
    ] {
        let program = crate::cli::parse_checked_program(&source("", body)).expect("checks");
        let tree = crate::interpreter::interpret(&program).map_err(|d| d.message);
        let code = crate::compiler::compile(&program).expect("compiles");
        let vm = crate::vm::Vm::new(&code).run().map_err(|d| d.message);
        assert_eq!(tree, vm, "{body}");
        assert_eq!(vm.as_deref().map_err(String::as_str), want, "{body}");
    }
}

#[test]
fn the_check_follows_the_error_to_the_join() {
    for (label, decls, body, want) in [
        (
            "an unhandled join",
            "",
            "Task<int> t = spawn bad(1); discard t.join();",
            "call to `join` can throw `BadError`",
        ),
        (
            "the spawn is not where it throws",
            "",
            "try { Task<int> t = spawn bad(1); } catch (BadError e) {} Task<int> u = spawn bad(2); try { discard u.join(); } catch (OtherError e) {}",
            "call to `join` can throw `BadError`",
        ),
        (
            "a parameter has no place for it",
            "function take(Task<int> t): int { return t.join(); }",
            "discard take(spawn bad(1));",
            "Task<int> throws BadError",
        ),
        (
            "nor has a return type",
            "function start(): Task<int> { return spawn bad(1); }",
            "discard start();",
            "Task<int> throws BadError",
        ),
        (
            "an assignment cannot add one",
            "",
            "mutable Task<int> t = spawn fine(); t = spawn bad(1);",
            "cannot assign `Task<int> throws BadError`",
        ),
        (
            "another error",
            "",
            "mutable var t = spawn bad(1); t = spawn other();",
            "cannot assign `Task<int> throws OtherError`",
        ),
    ] {
        let err = crate::cli::cmd_check(&source(decls, body)).expect_err(label);
        assert!(err.contains(want), "{label}: {err}");
    }
    // A task that cannot throw goes where one that can is expected.
    let src = source(
        "",
        "mutable var t = spawn bad(1); t = spawn fine(); try { discard t.join(); } catch (BadError e) {}",
    );
    crate::cli::cmd_check(&src).expect("a narrower task");
}
