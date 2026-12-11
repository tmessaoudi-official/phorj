//! Tests: VM-VIRTUAL-CALL-ARITY-UNGUARDED. A virtual call is compiled with the argument count of
//! the STATIC receiver's signature and dispatched on the runtime class. The tree-walker checks the
//! callee's arity after dispatch and faults; the VM entered the callee anyway, so a mismatch the
//! checker missed (OVERRIDE-ARITY-UNCHECKED found seven channels) read the caller's operand stack
//! as parameters: silent wrong output on the default engine. No checked program reaches a mismatch
//! today, so the test makes one: it checks a sound override, then changes `Sub.m`'s parameter list
//! in the checked AST, and runs the tree-walker and the VM (JIT on and off) on that same program.

use super::super::pipeline::vm_for;
use crate::ast::{ClassMember, Item};

/// `hot` calls through a `Base` receiver (the VM's virtual dispatch: the JIT declines a receiver
/// of unknown class); `hot2` through an exact `Sub` (compiled by the JIT while the arities agree).
fn src(entry: &str) -> String {
    format!(
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
import Core.Output;\n\
open class Base {{ open function m(int a) -> int {{ return a; }} }}\n\
class Sub extends Base {{ function m(int a) -> int {{ return 7; }} }}\n\
function hot(Base b) -> int {{ mutable int s = 0; mutable int i = 0; \
while (i < 200) {{ s = s + b.m(1); i = i + 1; }} return s; }}\n\
function hot2() -> int {{ Sub o = new Sub(); mutable int s = 0; mutable int i = 0; \
while (i < 200) {{ s = s + o.m(1); i = i + 1; }} return s; }}\n\
#[Entry(kind: EntryKind.Cli)] function main() -> void {{\n\
  Base b = new Sub(); Output.printLine(\"{{{entry}}}\"); }}"
    )
}

/// The checked program with `Sub.m` given one more parameter (`more`) or none.
fn mutated(entry: &str, more: bool) -> crate::ast::Program {
    let unit = crate::loader::load_loose_src(&src(entry)).unwrap();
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
                    if more {
                        let mut extra = f.params[0].clone();
                        extra.name = "z".to_string();
                        f.params.push(extra);
                    } else {
                        f.params.clear();
                    }
                }
            }
        }
    }
    assert_eq!(hit, 1, "the mutation must find `Sub.m`");
    prog
}

#[test]
fn a_virtual_call_with_the_wrong_arity_faults_like_the_tree_walker() {
    // The sound program runs on both legs first, so a fault below is the mutation's.
    for entry in ["hot(b)", "hot2()", "b.m(1) * 200"] {
        let unit = crate::loader::load_loose_src(&src(entry)).unwrap();
        let prog = crate::cli::check_and_expand(&unit.program, &unit.diag_src).unwrap();
        assert_eq!(crate::interpreter::interpret(&prog).unwrap(), "1400\n");
    }
    for (entry, more, want, got) in [
        ("hot(b)", true, 2, 1),
        ("hot(b)", false, 0, 1),
        ("hot2()", true, 2, 1),
        ("hot2()", false, 0, 1),
        // One call: the site's first sight of `Sub`, never a cache hit.
        ("b.m(1)", true, 2, 1),
    ] {
        let prog = mutated(entry, more);
        let tree = crate::interpreter::interpret(&prog).unwrap_err().render("");
        assert!(
            tree.contains(&format!("method `m` expects {want} args, got {got}")),
            "{entry}: tree-walker: {tree}"
        );
        let program = crate::compiler::compile(&prog).unwrap();
        for jit in [true, false] {
            crate::vm::set_jit_enabled(jit);
            let vm = vm_for(&program).run();
            crate::vm::set_jit_enabled(true);
            let vm = match vm {
                Ok(out) => panic!("VM ({entry}, jit {jit}, more {more}) ran the callee: {out:?}"),
                Err(e) => e.render(""),
            };
            assert_eq!(tree, vm, "{entry}, jit {jit}, more {more}");
        }
    }
}

#[test]
fn an_overloaded_virtual_call_with_the_wrong_arity_matches_no_overload_on_every_leg() {
    // An overloaded set is never cached and its selector keeps only candidates of the call's
    // argument count, so a mismatch is "no overload matches" on both legs, never a callee entered
    // on the caller's stack. `Sub.m(int)` gains a parameter in the checked AST.
    let src = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
import Core.Output;\n\
open class Base { open function m(int a) -> int { return a; } }\n\
class Sub extends Base { function m(int a) -> int { return 7; }\n\
  function m(string s) -> int { return 8; } }\n\
#[Entry(kind: EntryKind.Cli)] function main() -> void {\n\
  Base b = new Sub(); Output.printLine(\"{b.m(1)}\"); }";
    let unit = crate::loader::load_loose_src(src).unwrap();
    let mut prog = crate::cli::check_and_expand(&unit.program, &unit.diag_src).unwrap();
    assert_eq!(crate::interpreter::interpret(&prog).unwrap(), "7\n");
    let mut hit = 0;
    for item in &mut prog.items {
        let Item::Class(c) = item else { continue };
        if !c.name.ends_with("Sub") {
            continue;
        }
        for m in &mut c.members {
            if let ClassMember::Method(f) = m {
                if f.name == "m" && f.params[0].name == "a" {
                    hit += 1;
                    let mut extra = f.params[0].clone();
                    extra.name = "z".to_string();
                    f.params.push(extra);
                }
            }
        }
    }
    assert_eq!(hit, 1, "the mutation must find `Sub.m(int)`");
    let tree = crate::interpreter::interpret(&prog).unwrap_err().render("");
    assert!(
        tree.contains("no overload of `m` matches"),
        "tree-walker: {tree}"
    );
    let program = crate::compiler::compile(&prog).unwrap();
    for jit in [true, false] {
        crate::vm::set_jit_enabled(jit);
        let vm = vm_for(&program).run();
        crate::vm::set_jit_enabled(true);
        assert_eq!(tree, vm.unwrap_err().render(""), "jit {jit}");
    }
}

#[cfg(feature = "jit")]
#[test]
fn the_exact_receiver_loop_runs_on_the_jit_while_the_arities_agree() {
    // Grounds the `hot2()` rows above: the sound program serves `hot2` natively (`hits > 0`), so
    // the mutated rows test the JIT's decline of a mismatched site, not a VM-only path.
    let unit = crate::loader::load_loose_src(&src("hot2()")).unwrap();
    let prog = crate::cli::check_and_expand(&unit.program, &unit.diag_src).unwrap();
    let program = crate::compiler::compile(&prog).unwrap();
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let out = crate::vm::Vm::new(&program).with_jit(cache.clone()).run();
    assert_eq!(out.unwrap(), "1400\n");
    assert!(cache.borrow().hits > 0, "hot2 must run on the JIT");
}
