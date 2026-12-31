//! Programs made at random, for what no fixture thought of: which ops lie side by side. Each runs on the VM with its
//! steps, on the VM op by op (the same bytecode, so also the same lines in a trace), with native code and on the
//! tree-walker.
//!
//! `PHORJ_STEPS_GEN_N` sets how many programs, `PHORJ_STEPS_GEN_SEED` the first seed. A failure prints the program.

mod cases;
mod expr;
mod program;

use super::{Step, Steps};
use crate::chunk::BytecodeProgram;
use crate::diagnostic::Diagnostic;
use crate::vm::Vm;
use std::cell::Cell;
use std::collections::BTreeSet;

const PROGRAMS: u64 = 300;
const FIRST_SEED: u64 = 0x5EED_0911;

/// Every kind of [`Step`].
const KINDS: &[&str] = &[
    "Op",
    "Const",
    "Int",
    "Local",
    "SetLocal",
    "Pops",
    "Jump",
    "Back",
    "Branch",
    "Payload",
    "Tag",
    "Cases",
    "IsNull",
    "NotNull",
    "Less",
    "Same",
    "Order",
    "Sum",
    "SumInt",
    "SumLocal",
    "Count",
    "Within",
    "Item",
    "LocalField",
    "Field",
    "SetField",
    "Index",
    "Instance",
    "Elements",
    "Len",
    "Not",
    "Method",
    "Seq",
    "Json",
    "Map",
    "Native",
    "NativeOf",
    "LengthOf",
    "Length",
    "Compare",
    "Call",
    "Ask",
    "Record",
    "Return",
    "ReturnLocal",
    "ReturnConst",
    "Leave",
    "Find",
];

fn kind(step: &Step) -> String {
    let all = format!("{step:?}");
    all.split('(').next().unwrap_or_default().into()
}

thread_local! {
    /// [`Steps::read`] makes no steps here.
    pub(super) static OP_BY_OP: Cell<bool> = const { Cell::new(false) };
}

fn number(key: &str, default: u64) -> u64 {
    let given = std::env::var(key).ok();
    given.and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn compiled(src: &str) -> Result<BytecodeProgram, String> {
    let unit = crate::loader::load_loose_src(src)?;
    let (checked, reified) = crate::cli::check_and_expand_reified(&unit.program, &unit.diag_src)?;
    crate::compiler::compile_with(&checked, &reified).map_err(|e| e.to_string())
}

/// The output, and the fault that ended it with its message, place and trace.
type Done = (String, Option<Diagnostic>);

fn done(vm: Vm) -> Done {
    match vm.run_main_keeping_output() {
        Ok((out, _)) => (out, None),
        Err(fault) => (fault.stdout.clone(), Some(fault.diag.clone())),
    }
}

/// What the program does, and the kinds of steps it was read as.
fn ran(program: &BytecodeProgram, op_by_op: bool) -> (Done, BTreeSet<String>) {
    OP_BY_OP.set(op_by_op);
    let done = done(Vm::new(program));
    OP_BY_OP.set(false);
    let read = (program.functions.iter()).filter_map(|f| f.chunk.steps.0.get());
    let kinds = read.flat_map(|s: &Steps| s.steps.iter().map(kind));
    (done, kinds.collect())
}

/// What `program` does with native code, and how many functions of it ran as that.
#[cfg(feature = "jit")]
fn natively(program: &BytecodeProgram) -> (Done, u64) {
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let done = done(Vm::new(program).with_jit(cache.clone()));
    let hits = cache.borrow().hits;
    (done, hits)
}

#[cfg(not(feature = "jit"))]
fn natively(program: &BytecodeProgram) -> (Done, u64) {
    (done(Vm::new(program)), 1)
}

/// The kinds of steps of the program of `seed`, whether it ended in a fault, and whether some of it was native.
fn same_on_all(seed: u64) -> (BTreeSet<String>, bool, bool) {
    let src = program::program(seed);
    let bad = |what: String| -> ! { panic!("seed {seed}: {what}\n--- program ---\n{src}") };
    let of = || compiled(&src).unwrap_or_else(|e| bad(format!("does not compile: {e}")));
    let (steps, kinds) = ran(&of(), false);
    let (ops, none) = ran(&of(), true);
    assert_eq!(none.into_iter().collect::<Vec<_>>(), ["Op"]);
    if steps != ops {
        bad(format!("steps {steps:?}\n   ops {ops:?}"));
    }
    let tree = match crate::cli::cmd_treewalk_exit(&src) {
        Ok((out, _)) => (out, None),
        Err(fault) => (fault.stdout, Some(fault.message)),
    };
    let said = (steps.0.clone(), steps.1.as_ref().map(ToString::to_string));
    if tree != said {
        bad(format!("steps {said:?}\n  tree {tree:?}"));
    }
    let (native, hits) = natively(&of());
    if native != steps {
        bad(format!(" steps {steps:?}\nnative {native:?}"));
    }
    (kinds, steps.1.is_some(), hits > 0)
}

#[test]
fn steps_do_what_their_ops_do() {
    let n = number("PHORJ_STEPS_GEN_N", PROGRAMS);
    let first = number("PHORJ_STEPS_GEN_SEED", FIRST_SEED);
    let run = move || {
        let (mut kinds, mut faults, mut natives) = (BTreeSet::new(), 0, 0);
        for seed in first..first + n {
            let (more, fault, native) = same_on_all(seed);
            kinds.extend(more);
            faults += u64::from(fault);
            natives += u64::from(native);
        }
        (kinds, faults, natives)
    };
    let deep = std::thread::Builder::new().stack_size(256 << 20);
    let (kinds, faults, natives) = match deep.spawn(run).expect("a thread").join() {
        Ok(seen) => seen,
        Err(why) => std::panic::resume_unwind(why),
    };
    eprintln!("{n} programs, {faults} end in a fault, {natives} partly native, steps: {kinds:?}");
    // One that is never native compares the VM with itself.
    assert!(natives * 3 > n, "only {natives} of {n} ran native code");
    assert!(
        faults * 2 < n,
        "{faults} of {n} end in a fault: too few get to their end"
    );
    // A generator that never writes a kind of step says nothing about it.
    let never: Vec<_> = (KINDS.iter()).filter(|k| !kinds.contains(**k)).collect();
    assert_eq!(kinds.iter().find(|k| !KINDS.contains(&k.as_str())), None);
    assert!(n < PROGRAMS || never.is_empty(), "never made: {never:?}");
}
