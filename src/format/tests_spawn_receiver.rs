//! A spawned call used as a receiver keeps its parentheses: `(spawn mk()).join()` waits for the task, and
//! `spawn mk().join()` is the task of another call. Idempotence cannot see it (the wrong output is a
//! fixed point), so the meaning is compared too.

use super::tests::{assert_idempotent, assert_meaning_preserved, fmt};

#[test]
fn a_spawned_receiver_keeps_its_parentheses() {
    let src = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
        class J { constructor() {} function join(): int { Output.printLine(\"J.join\"); return 1; } }\n\
        function mk(): J { Output.printLine(\"mk\"); return new J(); }\n\
        #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { var x = (spawn mk()).join(); Output.printLine(\"end\"); }\n";
    let out = fmt(src);
    assert!(out.contains("(spawn mk()).join()"), "{out}");
    assert_idempotent(src);
    assert_meaning_preserved(src);
}
