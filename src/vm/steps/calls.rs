//! The calls of the steps: a function that only looks ([`super::glance`]) is answered in place, any other gets a frame.

use super::glance::Glancer;
use super::{put, Ask};
use crate::value::faults;
use crate::vm::Vm;

/// How a call went.
pub(super) enum Called {
    /// The frame of the callee is on top.
    Entered,
    /// The result is on the stack. The frame that ran goes on at this place.
    Looked(usize),
}

impl Vm<'_> {
    /// Whether the VM runs `func` itself: without a JIT, or because it was refused.
    #[inline(always)]
    pub(super) fn stays_here(&self, func: usize) -> bool {
        #[cfg(feature = "jit")]
        return self.plain[func] || self.jit.is_none();
        #[cfg(not(feature = "jit"))]
        {
            let _ = func;
            true
        }
    }

    /// `Op::Call` at `ip` of the frame `fr`: the arguments are on the stack.
    #[inline(always)]
    pub(super) fn called(&mut self, func: usize, ip: usize, fr: usize) -> Result<Called, String> {
        self.frames[fr].ip = ip + 1;
        if fr + 1 >= self.max_frames {
            return Err(faults::FAULT_STACK_OVERFLOW.to_string());
        }
        let arity = self.program.functions[func].arity;
        if let Some(glance) = self.running(func).glance() {
            let from = self.stack.len() - arity;
            let eyes = Glancer {
                program: self.program,
                caches: &self.field_caches,
            };
            let looked = put::put_by(&mut self.stack, |below, top| {
                eyes.glanced(func, glance, |i| below.get(from + i), top)
            });
            if looked {
                put::only(&mut self.stack, from, from + arity);
                return Ok(Called::Looked(ip + 1));
            }
        }
        self.enter_frame(func, arity)?;
        Ok(Called::Entered)
    }

    /// The row of [`Ask`] at `ip`, whose arguments are read where they lie. The function that asks and where its locals
    /// begin: `by`.
    #[inline(always)]
    pub(super) fn asked(
        &mut self,
        by: (usize, usize),
        ask: &Ask,
        ip: usize,
        fr: usize,
    ) -> Result<Called, String> {
        let program = self.program;
        let (consts, base) = (&program.functions[by.0].chunk.consts, by.1);
        if !self.stays_here(ask.func) {
            // Op by op, for `exec_op` makes the call.
            put::found(&mut self.stack, consts, |below, consts| {
                ask.args[0].map_or_else(|c| consts.get(c), |s| below.get(base + s))
            });
            return Ok(Called::Looked(ip + 1));
        }
        let behind = ip + ask.args.len() + 1;
        if fr + 1 < self.max_frames {
            if let Some(glance) = self.running(ask.func).glance() {
                let eyes = Glancer {
                    program,
                    caches: &self.field_caches,
                };
                let looked = put::put_by(&mut self.stack, |below, top| {
                    let arg = |i: usize| match *ask.args.get(i)? {
                        Ok(slot) => below.get(base + slot),
                        Err(c) => consts.get(c),
                    };
                    eyes.glanced(ask.func, glance, arg, top)
                });
                if looked {
                    return Ok(Called::Looked(behind));
                }
            }
        }
        for arg in &ask.args {
            put::found(&mut self.stack, consts, |below, consts| {
                arg.map_or_else(|c| consts.get(c), |s| below.get(base + s))
            });
        }
        self.frames[fr].ip = behind;
        if fr + 1 >= self.max_frames {
            return Err(faults::FAULT_STACK_OVERFLOW.to_string());
        }
        self.enter_frame(ask.func, ask.args.len())?;
        Ok(Called::Entered)
    }
}
