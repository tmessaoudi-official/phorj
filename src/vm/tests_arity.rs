//! Tests: a virtual call's arity check holds when its call site runs again on the same `Vm`.
//! The per-site inline cache skips the check on a hit, so the cache may only ever hold a target
//! that passed it. Every entry point consumes its `Vm` today and a non-throw fault ends the run, so
//! no shipped path re-enters a site after the fault; this test drives the run loop twice on one
//! `Vm` (child-module access) to pin that the cache cannot keep an unchecked target. The program
//! is made the way `cli/tests/virtual_arity.rs` makes it: a sound override, then `Sub.m` gains a
//! parameter in the checked AST, a mismatch no checked program reaches.

use super::{Frame, Vm};
use crate::ast::{ClassMember, Item};

const SRC: &str = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
import Core.Output;\n\
open class Base { open function m(int a) -> int { return a; } }\n\
class Sub extends Base { function m(int a) -> int { return 7; } }\n\
#[Entry(kind: EntryKind.Cli)] function main() -> void {\n\
  Base b = new Sub(); Output.printLine(\"{b.m(1)}\"); }";

#[test]
fn a_failed_arity_check_leaves_nothing_in_the_inline_cache() {
    let unit = crate::loader::load_loose_src(SRC).unwrap();
    let mut prog = crate::cli::check_and_expand(&unit.program, &unit.diag_src).unwrap();
    let mut hit = 0;
    for item in &mut prog.items {
        let Item::Class(c) = item else { continue };
        if !c.name.ends_with("Sub") {
            continue;
        }
        for m in &mut c.members {
            if let ClassMember::Method(f) = m {
                if f.name == "m" {
                    hit += 1;
                    let mut extra = f.params[0].clone();
                    extra.name = "z".to_string();
                    f.params.push(extra);
                }
            }
        }
    }
    assert_eq!(hit, 1, "the mutation must find `Sub.m`");
    let program = crate::compiler::compile(&prog).unwrap();
    assert!(!program.main_is_static && program.main_params == 0);
    let mut vm = Vm::new(&program);
    for round in 1..=2 {
        vm.frames.clear();
        vm.stack.clear();
        vm.handlers.clear();
        vm.frames.push(Frame {
            func: program.main,
            ip: 0,
            slot_base: 0,
        });
        let Err(err) = vm.run_to_completion() else {
            panic!("round {round}: the call ran to completion with the wrong arity");
        };
        assert!(
            err.message.contains("method `m` expects 2 args, got 1"),
            "round {round}: the same site must fault again, got {:?}",
            err.message
        );
    }
}
