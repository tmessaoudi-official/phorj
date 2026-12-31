//! The computed statics are set by a call of their own on both engines, so they agree on how deep a program may
//! call from there, and on the trace of one that calls too deep.

use phorj::cli::{cmd_run, cmd_treewalk};
use phorj::limits::MAX_CALL_DEPTH;

fn program(first: usize) -> String {
    format!(
        "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
         function deep(int n): int {{ if (n == 0) {{ return 0; }} return 1 + deep(n - 1); }}\n\
         class Kept {{ static int c = deep({first}); static int d = deep(3); }}\n\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{ Output.printLine(\"{{Kept.c}} {{Kept.d}} {{deep(4094)}}\"); }}\n"
    )
}

#[test]
fn a_static_counts_as_one_call_on_both_engines() {
    // One call sets the statics, `deep(n)` is n + 1 more.
    let last = MAX_CALL_DEPTH - 2;
    let fits = program(last);
    for run in [cmd_run, cmd_treewalk] {
        assert_eq!(run(&fits).expect("fits"), format!("{last} 3 4094\n"));
    }
    for over in [last + 1, last + 2, 1_000_000] {
        let [vm, tree] =
            [cmd_run, cmd_treewalk].map(|run| run(&program(over)).expect_err("too deep"));
        assert!(vm.contains("stack overflow"), "{vm}");
        assert_eq!(vm, tree, "{over}");
    }
}
