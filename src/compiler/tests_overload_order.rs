//! Compiler unit tests — overload sets are numbered in declaration order (DISASSEMBLE-OVERLOAD-ORDER,
//! Invariant 10). The ids used to follow `HashMap` iteration, so one program compiled to a different
//! numbering from one compile to the next; free-function ids show in `phg disassemble`, method ids
//! only in the program's tables, so both are pinned here.

use super::*;
use crate::parser::Parser;
use crate::tokenizer::lex;

const SRC: &str = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; \
    class A { function f(int n): int { return n; } function f(string s): int { return 1; } } \
    class B { function g(int n): int { return n; } function g(string s): int { return 2; } } \
    class C { function h(int n): int { return n; } function h(string s): int { return 3; } } \
    function p(int n): int { return n; } function p(string s): int { return 4; } \
    function q(int n): int { return n; } function q(string s): int { return 5; } \
    #[Entry(kind: EntryKind.Cli)] function main(): void {}";

fn compiled() -> crate::chunk::BytecodeProgram {
    let tokens = lex(SRC).expect("lex ok");
    let prog = Parser::new(tokens).parse_program().expect("parse ok");
    compile(&prog).expect("compile ok")
}

#[test]
fn overload_sets_follow_declaration_order_on_every_compile() {
    for _ in 0..16 {
        let program = compiled();
        let id = |class: &str, name: &str| program.method_overloads[&(class.into(), name.into())];
        // Free-function sets first, in source order (`p`, then `q`), then the method sets.
        assert_eq!(program.overloads.len(), 5);
        assert_eq!((id("A", "f"), id("B", "g"), id("C", "h")), (2, 3, 4));
        let free_ids: Vec<usize> = ["p", "q"]
            .iter()
            .map(|n| {
                let f = program
                    .overloads
                    .iter()
                    .position(|set| set.iter().all(|(_, fi)| program.functions[*fi].name == *n));
                f.expect("set")
            })
            .collect();
        assert_eq!(free_ids, vec![0, 1]);
    }
}
