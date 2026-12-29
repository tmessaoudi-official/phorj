//! The generated-program differential of the JIT against `--no-jit` that DEC-646 rules (2026-12-09):
//! seeded programs (`program`) run on the VM with and without the JIT from ONE compiled
//! `BytecodeProgram`, and must give the same `Result` (stdout, or the fault text). The tree-walker
//! oracle is asserted too, as a separate failure: a VM-vs-oracle mismatch is a non-JIT defect.
//!
//! A declined graph agrees trivially, so the test also counts, per feature, the functions whose
//! whole graph the JIT compiled (`Compiled::compile_unboxed`) in programs where native code ran
//! (`JitCache.hits`), and fails when a floor is missed: a generator that only reaches the VM
//! proves nothing. `PHORJ_JIT_GEN_N` sets the program count (default [`DEFAULT_N`]: the pre-commit
//! tier runs it); `PHORJ_JIT_GEN_SEED` the first seed. A failure prints the seed and the program.

mod catches;
mod copies;
mod lending;
mod loops;
mod program;

use std::time::Duration;

const DEFAULT_N: u64 = 150;
const FIRST_SEED: u64 = 0x5EED_0646;
/// A program that runs longer than this hangs (every generated program ends in well under a second).
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Outcome {
    faulted: bool,
    native: bool,
    /// The features of every function the JIT compiled as a graph root and ran natively.
    compiled: Vec<u32>,
    /// Why the JIT declined each function it did not compile (digits blanked, so reasons group).
    declines: Vec<String>,
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Compile once, as `phg run` does (Invariant 6: the reified path), and run the same program with and
/// without the JIT: whole (`main`, also against the tree-walker), then each driver on its own.
fn run_one(seed: u64) -> Result<Outcome, String> {
    let g = program::program(seed);
    let src = &g.src;
    let fail = |what: String| format!("seed {seed}: {what}\n--- program ---\n{src}");
    let unit = crate::loader::load_loose_src(src).map_err(|e| fail(format!("load: {e}")))?;
    let (checked, reified) = crate::cli::check_and_expand_reified(&unit.program, &unit.diag_src)
        .map_err(|e| {
            fail(format!(
                "the generator wrote a program that does not check: {e}"
            ))
        })?;
    let bytecode = crate::compiler::compile_with(&checked, &reified)
        .map_err(|e| fail(format!("compile: {e}")))?;
    let no_jit = crate::vm::Vm::new(&bytecode)
        .run()
        .map_err(|e| e.to_string());
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let jit = crate::vm::Vm::new(&bytecode)
        .with_jit(cache.clone())
        .run()
        .map_err(|e| e.to_string());
    if jit != no_jit {
        return Err(fail(format!("JIT {jit:?}\n  != --no-jit {no_jit:?}")));
    }
    let oracle = crate::cli::cmd_treewalk(src);
    if oracle != no_jit {
        return Err(fail(format!(
            "VM (no JIT involved) {no_jit:?}\n  != tree-walker {oracle:?} — a non-JIT defect"
        )));
    }
    // Each function's driver as its own entry, so a fault in one hides no other. A function counts as
    // compiled only when the JIT compiles the graph rooted at it AND its driver ran native code.
    let mut out = Outcome {
        faulted: no_jit.is_err(),
        ..Outcome::default()
    };
    for (name, features) in &g.fns {
        let driver = super::func_index(&bytecode, &format!("drive{name}"));
        let no_jit = crate::vm::Vm::new(&bytecode)
            .run_entry(driver, Vec::new())
            .map(|(_, stdout)| stdout)
            .map_err(|e| e.to_string());
        let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
        let jit = crate::vm::Vm::new(&bytecode)
            .with_jit(cache.clone())
            .run_entry(driver, Vec::new())
            .map(|(_, stdout)| stdout)
            .map_err(|e| e.to_string());
        if jit != no_jit {
            return Err(fail(format!(
                "driver drive{name}: JIT {jit:?}\n  != --no-jit {no_jit:?}"
            )));
        }
        let ran_native = cache.borrow().hits > 0;
        out.native |= ran_native;
        let idx = super::func_index(&bytecode, name);
        match crate::jit::Compiled::compile_unboxed(&bytecode, idx) {
            Ok(_) if ran_native => out.compiled.push(*features),
            Ok(_) => {}
            Err(e) => out.declines.push(
                format!("{e:?}")
                    .chars()
                    .map(|c| if c.is_ascii_digit() { '#' } else { c })
                    .collect(),
            ),
        }
    }
    Ok(out)
}

/// [`run_one`] on its own big-stack thread, bounded by [`TIMEOUT`]; a panic is reported with the seed.
fn run_bounded(seed: u64) -> Result<Outcome, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            let r = std::panic::catch_unwind(|| run_one(seed));
            let _ = tx.send(r.unwrap_or_else(|_| {
                Err(format!(
                    "seed {seed}: panicked\n--- program ---\n{}",
                    program::program(seed).src
                ))
            }));
        })
        .expect("spawn");
    match rx.recv_timeout(TIMEOUT) {
        Ok(r) => r,
        Err(_) => Err(format!(
            "seed {seed}: still running after {TIMEOUT:?} (a hang)\n--- program ---\n{}",
            program::program(seed).src
        )),
    }
}

#[test]
fn the_jit_agrees_with_no_jit_on_generated_programs() {
    let n = env_u64("PHORJ_JIT_GEN_N", DEFAULT_N);
    let first = env_u64("PHORJ_JIT_GEN_SEED", FIRST_SEED);
    let (mut faulted, mut native) = (0u64, 0u64);
    let mut per_feature = vec![0u64; program::FEATURES.len()];
    let mut declines = std::collections::BTreeMap::<String, u64>::new();
    for seed in first..first + n {
        eprintln!("jit-gen seed {seed}"); // names the seed even if the process dies natively
        let o = run_bounded(seed).unwrap_or_else(|e| panic!("{e}"));
        faulted += u64::from(o.faulted);
        native += u64::from(o.native);
        for f in &o.compiled {
            for (bit, count) in per_feature.iter_mut().enumerate() {
                *count += u64::from(f & (1 << bit) != 0);
            }
        }
        for d in o.declines {
            *declines.entry(d).or_default() += 1;
        }
    }
    let mut declines: Vec<(String, u64)> = declines.into_iter().collect();
    declines.sort_by_key(|d| std::cmp::Reverse(d.1));
    for (reason, count) in declines.iter().take(8) {
        eprintln!("jit-gen: declined {count}x: {reason}");
    }
    let report: Vec<String> = program::FEATURES
        .iter()
        .zip(&per_feature)
        .map(|((name, _), c)| format!("{name}: {c}"))
        .collect();
    eprintln!(
        "jit-gen: {n} programs, {native} ran native code, {faulted} faulted\n  compiled functions per feature: {}",
        report.join(", ")
    );
    assert!(
        native * 2 >= n,
        "fewer than half the programs ran native code ({native}/{n})"
    );
    for ((name, gated), c) in program::FEATURES.iter().zip(&per_feature) {
        assert!(
            !gated || *c * 50 >= n,
            "feature `{name}` reached the JIT in only {c} compiled functions over {n} programs"
        );
    }
}
