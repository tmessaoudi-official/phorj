//! Instance ops decided by the receiver's RUNTIME class rather than its compile-time type (plan
//! row 4b, VM-WITH-STATIC-CLASS): `with` on a receiver whose class may be a subclass, and property
//! hooks read or written through a supertype or an erased (`CTy::Other`) receiver. The tree-walker
//! — the oracle — always dispatches on the runtime class; these ops make the VM do the same at the
//! sites where the compiler cannot prove the class.

use super::*;
use crate::value::faults;

#[cfg(test)]
#[path = "tests_arity.rs"]
mod tests_arity;

impl Vm<'_> {
    /// `Op::CloneInstance`: pop an instance, push a shallow copy (same class, layout, field values).
    pub(super) fn op_clone_instance(&mut self) -> Result<(), String> {
        match self.pop() {
            Value::Instance(base) => {
                crate::value::alloc::note_object(base.layout.len());
                let copy = Instance {
                    class: base.class.clone(),
                    layout: base.layout.clone(),
                    fields: RefCell::new(base.fields.borrow().clone()),
                };
                self.stack.push(Value::Instance(Rc::new(copy)));
                Ok(())
            }
            // Same text as the interpreter's `with` on a non-instance.
            other => Err(format!(
                "`with` requires a class instance, got {}",
                other.type_name()
            )),
        }
    }

    /// The runtime class's method named `names[hook]`, if it has one — the same `methods` table and
    /// key `CallMethod` resolves through (a hook is never overloaded). Cached per op site exactly as
    /// `CallMethod` caches its target, keyed on the class-name pointer; `NO_HOOK` caches "this class
    /// has no hook", so a monomorphic site does no lookup and no `String` allocation after its first run.
    ///
    /// Inside `name`'s own hook on the same object the property is its stored value (DEC-608). The
    /// compiler reads `this.<name>` there as a plain field; this answers another name of that object.
    #[inline]
    pub(super) fn runtime_hook(
        &self,
        inst: &Instance,
        hook: usize,
        (func, at): (usize, usize),
    ) -> Option<usize> {
        const NO_HOOK: u32 = u32::MAX;
        if self.own_hooks[func] {
            let this = self.frames.last().map(|f| &self.stack[f.slot_base]);
            let same = matches!(this, Some(Value::Instance(t)) if std::ptr::eq(&**t, inst));
            let running = crate::chunk::hook_property(&self.program.functions[func].name);
            if same && running == crate::chunk::hook_property(&self.program.names[hook]) {
                return None;
            }
        }
        let class_ptr: *const u8 = inst.class.as_ptr();
        let cell = &self.method_caches[func][at];
        let (cached_class, cached) = cell.get();
        if cached_class == class_ptr {
            return (cached != NO_HOOK).then_some(cached as usize);
        }
        let key = (inst.class.to_string(), self.program.names[hook].clone());
        let found = self.program.methods.get(&key).copied();
        cell.set((class_ptr, found.map_or(NO_HOOK, |f| f as u32)));
        found
    }

    /// VM-VIRTUAL-CALL-ARITY-UNGUARDED: a `CallMethod` site passes the argument count of the static
    /// receiver's signature, and the runtime class's method may declare another (a checker miss).
    /// Checked on every cache miss, after overload selection and BEFORE the cache is filled, so a
    /// hit (which skips it) only ever finds a checked target; the tree-walker's fault text.
    pub(super) fn check_method_arity(
        &self,
        target: usize,
        argc: usize,
        name_idx: usize,
    ) -> Result<(), String> {
        let want = self.program.functions[target].arity - 1; // slot 0 is `this`
        if want == argc {
            return Ok(());
        }
        Err(faults::method_arity(
            crate::ast::split_key(&self.program.names[name_idx]).0,
            want,
            argc,
        ))
    }

    /// Enter `func` with the `argc + 1` values on top of the stack as its slots (receiver = `this`),
    /// exactly as `CallMethod` does once it has resolved its target.
    fn enter_hook(&mut self, func: usize, argc: usize) -> Result<(), String> {
        if self.frames.len() >= self.max_frames {
            return Err(faults::FAULT_STACK_OVERFLOW.to_string());
        }
        let slot_base = self.pop_n_start(argc + 1);
        self.frames.push(Frame {
            func,
            ip: 0,
            slot_base,
        });
        Ok(())
    }

    /// The stored-field slot of `names[field]` in `inst`, through this site's `field_caches` entry
    /// exactly as `GetField` resolves it: a monomorphic site skips the layout hash after its first run.
    #[inline]
    pub(super) fn cached_slot(
        &self,
        inst: &Instance,
        field: usize,
        (func, at): (usize, usize),
    ) -> Option<usize> {
        let lp: *const crate::value::ClassLayout = Rc::as_ptr(&inst.layout);
        let cell = &self.field_caches[func][at];
        let (cached, cslot) = cell.get();
        if std::ptr::eq(cached, lp) {
            return Some(cslot as usize);
        }
        let s = inst.layout.slot(&self.program.names[field])?;
        cell.set((lp, s as u32));
        Some(s)
    }

    /// A backed enum value's scalar backing (DEC-302) — `Op::EnumValue`, and `GetFieldOrHook` when an
    /// untyped receiver turns out to be an enum (plan row 4b, panel round 2).
    pub(super) fn enum_backing(&self, ev: &crate::value::EnumVal) -> Result<Value, String> {
        self.program
            .enum_descs
            .iter()
            .find(|d| d.ty == ev.ty && d.variant == ev.variant)
            .and_then(|d| d.backing.clone())
            .ok_or_else(|| {
                format!(
                    "enum `{}` variant `{}` has no backing value",
                    ev.ty, ev.variant
                )
            })
    }

    /// `Op::GetFieldOrHook(field, hook)`: `[.., instance]` → the hook's result, or the stored field.
    /// The receiver is read in place: the stored value replaces it, or it becomes the hook's `this`.
    /// A backed enum read as `.value` (behind a receiver the compiler could not type) reads its backing.
    pub(super) fn op_get_field_or_hook(
        &mut self,
        field: usize,
        hook: usize,
        (func, fr): (usize, usize),
    ) -> Result<(), String> {
        let site = (func, self.frames[fr].ip - 1); // this op's own index keys its caches
        let top = self.stack.len() - 1;
        let stored = match &self.stack[top] {
            Value::Instance(inst) => match self.runtime_hook(inst, hook, site) {
                Some(f) => Err(f),
                // An absent slot faults exactly as `GetField` does (`no field … on …`).
                None => Ok(self
                    .cached_slot(inst, field, site)
                    .and_then(|s| inst.fields.borrow()[s].clone())
                    .ok_or_else(|| faults::no_field(&self.program.names[field], &inst.class))),
            },
            Value::Enum(ev) if self.program.names[field] == "value" => Ok(self.enum_backing(ev)),
            v => {
                return Err(format!(
                    "cannot read `.{}` on {}",
                    self.program.names[field],
                    v.type_name()
                ))
            }
        };
        match stored {
            Ok(value) => {
                self.stack[top] = value?;
                Ok(())
            }
            Err(f) => self.enter_hook(f, 0),
        }
    }

    /// `Op::SetFieldOrHook(field, hook)`: `[.., instance, value]` → `[.., Unit]`.
    pub(super) fn op_set_field_or_hook(
        &mut self,
        field: usize,
        hook: usize,
        (func, fr): (usize, usize),
    ) -> Result<(), String> {
        let site = (func, self.frames[fr].ip - 1); // this op's own index keys its caches
        let receiver = self.stack.len() - 2;
        if let Value::Instance(inst) = &self.stack[receiver] {
            if let Some(f) = self.runtime_hook(inst, hook, site) {
                return self.enter_hook(f, 1);
            }
        }
        let value = self.pop();
        match self.pop() {
            Value::Instance(inst) => {
                if let Some(s) = self.cached_slot(&inst, field, site) {
                    inst.fields.borrow_mut()[s] = Some(value);
                }
                // A name not in the layout is dropped, as the oracle's `set_field` does: a hook-only
                // property written on a class that neither declares nor inherits the hook (an
                // inherited `$set` is aliased in `methods` and found above — DEC-572).
                self.stack.push(Value::Unit);
                Ok(())
            }
            v => Err(format!(
                "cannot set `.{}` on {}",
                self.program.names[field],
                v.type_name()
            )),
        }
    }
}
