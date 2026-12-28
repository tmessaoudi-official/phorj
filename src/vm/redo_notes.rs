//! What `PHORJ_JIT_EXPLAIN` says when a call or a loop that has native code runs on the VM all the same. Mostly the
//! native run had started, so it costs both; no output changes, so without a word here it is only slow.

use super::JitCache;
use crate::chunk::BytecodeProgram;

impl JitCache {
    /// Native code stopped in `func`, for `cause`, and the VM runs the call from its start. Reported the first time,
    /// the 10th, the 100th and so on, so a function that stops in every call does not fill the terminal.
    pub(super) fn call_redone(
        &mut self,
        program: &BytecodeProgram,
        func: usize,
        cause: impl Fn() -> &'static str,
    ) {
        self.redos += 1;
        let times = self.stops.entry(func).or_insert(0);
        *times += 1;
        if times
            .checked_ilog10()
            .is_some_and(|e| *times == 10u64.pow(e))
            && explains()
        {
            eprintln!(
                "phg: jit gave a call of `{}` back to the VM ({times} so far) — {}",
                program.functions[func].name,
                cause()
            );
        }
    }

    /// The same for the loop of `func` at `head`, which is not tried again.
    pub(super) fn loop_redone(
        &mut self,
        program: &BytecodeProgram,
        (func, head): (usize, usize),
        cause: &str,
    ) {
        self.loop_redos += 1;
        self.loops.insert((func, head), None);
        if explains() {
            let f = &program.functions[func];
            eprintln!(
                "phg: jit gave the loop at line {} of `{}` back to the VM — {cause}",
                f.chunk.lines[head], f.name
            );
        }
    }
}

fn explains() -> bool {
    std::env::var_os("PHORJ_JIT_EXPLAIN").is_some()
}
