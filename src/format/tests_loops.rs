//! An iteration loop keeps every binding, in a block and in a lambda's body alike.

use super::tests::{assert_meaning_preserved, fmt};

const HEAD: &str =
    "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;\n";

/// Each loop, as the canonical printer writes its head.
const LOOPS: &[(&str, &str)] = &[
    ("for (int n in ns)", "Output.printLine(\"{n}\");"),
    (
        "for (string k, int v in scores)",
        "Output.printLine(\"{k} {v}\");",
    ),
    (
        "foreach (scores as k => v)",
        "Output.printLine(\"{k} {v}\");",
    ),
    (
        "foreach (scores as string k => v)",
        "Output.printLine(\"{k} {v}\");",
    ),
    ("foreach (ns as n)", "Output.printLine(\"{n}\");"),
    ("for ((a, b) in pairs)", "Output.printLine(\"{a} {b}\");"),
    (
        "for ((int a, b) in pairs)",
        "Output.printLine(\"{a} {b}\");",
    ),
    (
        "for ((int) => int f in fs)",
        "Output.printLine(\"{f(2)}\");",
    ),
    (
        "for ((int, string) p in pairs)",
        "var (a, b) = p; Output.printLine(\"{a}{b}\");",
    ),
    (
        "for (string k, (int) => int f in named)",
        "Output.printLine(\"{k} {f(3)}\");",
    ),
    (
        "foreach (ns as n with int i)",
        "if (n == 1) { continue; } Output.printLine(\"{i} {n}\");",
    ),
    (
        "foreach (ns as int n with int i)",
        "Output.printLine(\"{i} {n}\");",
    ),
    (
        "foreach (scores as string k => v with int i)",
        "Output.printLine(\"{i} {k} {v}\");",
    ),
    ("foreach (fs as (int) => int f with int i)", ""),
    (
        "foreach (fs as (int) => int f)",
        "Output.printLine(\"{f(4)}\");",
    ),
];

fn program(body: &str) -> String {
    format!(
        "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
         List<int> ns = [1, 2]; Map<string, int> scores = [\"a\" => 1, \"b\" => 2];\n\
         List<(int, string)> pairs = [(1, \"x\"), (2, \"y\")];\n\
         List<(int) => int> fs = [function(int n) => n + 1, function(int n) => n * 10];\n\
         Map<string, (int) => int> named = [\"up\" => function(int n) => n + 1];\n\
         {body}\n}}"
    )
}

#[test]
fn an_iteration_loop_keeps_its_bindings_in_a_block_and_in_a_lambda() {
    for (head, body) in LOOPS {
        for src in [
            program(&format!("{head} {{ {body} }}")),
            program(&format!(
                "var run = function(): void {{ {head} {{ {body} }} }}; run();"
            )),
        ] {
            assert_meaning_preserved(&src);
            let out = fmt(&src);
            // A typed `foreach` has no spelling of its own in the tree: it prints as the typed `for`.
            let head = match *head {
                "foreach (fs as (int) => int f)" => "for ((int) => int f in fs)",
                other => other,
            };
            assert!(out.contains(head), "{head}\n{out}");
        }
    }
}
