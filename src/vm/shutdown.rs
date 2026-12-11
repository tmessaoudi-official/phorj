//! VM — running `Runtime.onShutdown` handlers (DEC-204, shape DEC-497).
//!
//! Split out of `mod.rs`, which is grandfathered under Invariant 13 and must not grow.
//!
//! The whole reason this is not two lines inside `run_main`: a handler runs AFTER `main`, so the
//! frame stack is EMPTY, and the re-entrant `call_closure_value` is only correct with a caller frame
//! beneath it (it ends in `self.pop()`, and `do_return` pushes the return value only
//! `if !self.frames.is_empty()`). The first version used it and panicked with
//! `vm stack underflow (compiler bug)` — through the no-crash contract. The bottom-frame contract is
//! `run_to_completion` + `exit_value`, the same one `run_entry` and `run_closure_entry` use.

use super::*;

impl Vm<'_> {
    /// Run and clear this thread's `Runtime.onShutdown` handlers (DEC-204, shape DEC-497).
    ///
    /// A handler's fault is REPORTED and does not become the program's exit status: it runs after
    /// `main`'s result is decided, so letting it overwrite that result would let a cleanup routine
    /// turn a successful run into a failing one, or replace a real diagnosis with a later one. Every
    /// handler runs even if an earlier faulted. Must stay byte-identical with the interpreter's
    /// `run_shutdown_handlers` — the parity spine covers this path like any other.
    /// `Some(n)` when a handler called `Runtime.exit(n)`: no later handler runs and `n` is the exit
    /// code, PHP's `exit()` in a `register_shutdown_function` callback (DEC-238, DEC-497;
    /// SHUTDOWN-HANDLER-EXIT-LEAKS).
    pub(super) fn run_shutdown_handlers(&mut self) -> Option<i64> {
        // The program is over, however it ended. After a fault or a `Runtime.exit` inside a nested
        // call, the frames, operand stack and `try` handlers of the ended program are still here, so
        // a handler pushed as a "root" frame sat on top of `main`'s and its return RESUMED `main`
        // after the fault or exit point — printing the handler's `Unit` and then running code the
        // program never reached (DEC-530's differential found it; the interpreter unwinds and never
        // did this). A stale `try` handler could likewise catch a handler's fault and jump into
        // `main`. Unwind all three, which is also what the root-frame contract below assumes.
        self.frames.clear();
        self.stack.clear();
        self.handlers.clear();
        crate::shutdown::take_handlers()
            .iter()
            .find_map(|h| self.report_shutdown_handler(h))
    }

    /// Run ONE handler and report its fault to stderr. The cooperative driver runs each handler as
    /// its own task through this, so a handler that blocks cannot keep the next one from running.
    /// `Some(n)` when the handler called `Runtime.exit(n)`, which is not a fault.
    pub(super) fn report_shutdown_handler(&mut self, h: &Value) -> Option<i64> {
        let msg = self.run_shutdown_handler(h).err()?;
        let code = crate::chunk::exit_sentinel_code(&msg);
        if code.is_none() {
            eprintln!("phg: a Runtime.onShutdown handler faulted ({msg}); continuing shutdown");
        }
        code
    }

    /// Run ONE handler as a ROOT frame.
    ///
    /// This deliberately does not use `call_closure_value`, and the difference is not stylistic —
    /// that method ends in `self.pop()`, which is only correct with a caller frame beneath it,
    /// because `do_return` pushes the return value `if !self.frames.is_empty()`. `main` has already
    /// returned by the time a handler runs, so the frame stack is EMPTY and the pop underflowed:
    /// `vm stack underflow (compiler bug)`, a panic, straight through the no-crash contract. The
    /// bottom-frame contract is `run_to_completion` + `exit_value`, the same one `run_entry` and
    /// `run_closure_entry` use. `shutdown_handlers_run_after_main_in_registration_order_on_every_leg` pins it.
    fn run_shutdown_handler(&mut self, handler: &Value) -> Result<(), String> {
        let cd = match handler {
            Value::Closure(cd) => cd.clone(),
            v => return Err(format!("cannot call {} as a function", v.type_name())),
        };
        let (func_idx, captures): (usize, &[Value]) = match cd.as_ref() {
            crate::value::ClosureData::Byte { func, captures } => (*func, captures),
            _ => return Err("expected a bytecode closure".to_string()),
        };
        let f = &self.program.functions[func_idx];
        if f.arity != f.n_captures {
            return Err(format!(
                "a Runtime.onShutdown handler takes no parameters, but this one takes {}",
                f.arity - f.n_captures
            ));
        }
        let slot_base = self.stack.len();
        self.stack.extend(captures.iter().cloned());
        self.frames.push(Frame {
            func: func_idx,
            ip: 0,
            slot_base,
        });
        self.run_to_completion().map_err(|d| d.message)?;
        // Leave the operand stack as we found it: a handler runs after `main`, so anything it leaves
        // behind is pure residue, and the next handler's `slot_base` must not drift upward.
        self.stack.truncate(slot_base);
        Ok(())
    }
}
