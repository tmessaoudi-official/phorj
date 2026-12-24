//! Expression compilation — `obj with { f = e, … }` (clone-with), split from `calls.rs`
//! (Invariant 13).

use super::*;

impl Compiler<'_> {
    /// `obj with { f = e, … }` (M-mut.4a). Reconstruct a fresh instance: evaluate `obj` into a
    /// scratch slot, then push each descriptor field in order — the override expr if named, else a
    /// `GetField` re-read of the source — and `MakeInstance` (which runs **no** constructor body,
    /// Fork 2 = B). Collapse the new instance over the scratch slot so the expression leaves one
    /// value. No new `Op`. The checker proved `obj` is a concrete class and the names are its fields.
    pub(in crate::compiler) fn compile_clone_with(
        &mut self,
        object: &Expr,
        fields: &[(String, Expr)],
        line: u32,
    ) -> Result<(), String> {
        // Plan row 4b: the compile-time build below is exact only for a class nobody extends AND
        // overrides already in declaration order (it evaluates them in that order). Anything else —
        // a supertype, an erased receiver, out-of-order overrides, an initialized field — clones the RUNTIME instance and
        // writes each override in SOURCE order, exactly as the interpreter does.
        // DEC-571: when some class hooks an overridden field, clone the runtime instance, evaluate every
        // override, then write each in source order through `SetFieldOrHook` (the runtime class's set
        // hook, else the slot), as PHP's `clone($o, [...])` does. The interpreter mirrors it. An exact
        // receiver class (nothing extends it) decides from its own `method_rets`, as the constructor
        // does, so an unhooked class keeps the static build whatever other classes hook.
        let exact = match self.ctype(object)? {
            CTy::Class(name) if self.is_exact_class(&name) => Some(name),
            _ => None,
        };
        let hooked = |c: &Self, f: &str| {
            let setter = format!("{f}$set");
            match &exact {
                Some(cls) => c.method_rets.contains_key(&(cls.clone(), setter)),
                None => c.any_class_has(&setter),
            }
        };
        if fields.iter().any(|(f, _)| hooked(self, f)) {
            self.expr(object)?; // [.., src]
            self.emit(Op::CloneInstance, line); // [.., copy]
            let copy_slot = self.height - 1;
            for (_, e) in fields {
                self.expr(e)?; // [.., copy, v1 .. vn]
            }
            for (i, (fname, _)) in fields.iter().enumerate() {
                self.emit(Op::GetLocal(copy_slot), line); // [.., copy, vs.., copy]
                self.emit(Op::GetLocal(copy_slot + 1 + i), line); // [.., copy, vs.., copy, vi]
                let fidx = self.field_name_index(fname)?;
                if hooked(self, fname) {
                    let hidx = self.field_name_index(&format!("{fname}$set"))?;
                    self.emit(Op::SetFieldOrHook(fidx, hidx), line); // [.., copy, vs.., unit]
                    self.emit(Op::Pop, line);
                } else {
                    self.emit(Op::SetField(fidx), line);
                }
            }
            for _ in fields {
                self.emit(Op::Pop, line); // drop the evaluated overrides → [.., copy]
            }
            return Ok(());
        }
        let static_desc = match self.ctype(object)? {
            CTy::Class(name) if self.is_exact_class(&name) => self
                .class_descs
                .iter()
                .position(|d| d.class.as_ref() == name),
            _ => None,
        }
        .filter(|&d| {
            // A field with an initializer is no operand of `MakeInstance`.
            if self.class_descs[d].layout.len() != self.class_descs[d].fields.len() {
                return false;
            }
            let pos = |n: &String| self.class_descs[d].fields.iter().position(|f| f == n);
            let order: Vec<Option<usize>> = fields.iter().map(|(n, _)| pos(n)).collect();
            order.iter().all(Option::is_some) && order.windows(2).all(|w| w[0] < w[1])
        });
        let Some(desc_idx) = static_desc else {
            self.expr(object)?; // [.., src]
            self.emit(Op::CloneInstance, line); // [.., copy] — its runtime class and fields
            let copy_slot = self.height - 1; // numeric scratch, like the static path below
            for (fname, e) in fields {
                self.emit(Op::GetLocal(copy_slot), line); // [.., copy, copy]
                self.expr(e)?; // [.., copy, copy, override]
                let idx = self.field_name_index(fname)?;
                self.emit(Op::SetField(idx), line); // [.., copy]
            }
            return Ok(());
        };
        let field_names = self.class_descs[desc_idx].fields.clone();
        self.expr(object)?; // [.., src]
        let src_slot = self.height - 1; // numeric scratch (transients may sit below), like `compile_match`
        for fname in &field_names {
            if let Some((_, e)) = fields.iter().find(|(n, _)| n == fname) {
                self.expr(e)?; // [.., override]
            } else {
                self.emit(Op::GetLocal(src_slot), line); // [.., src]
                let idx = self.field_name_index(fname)?;
                self.emit(Op::GetField(idx), line); // [.., src.field]
            }
        }
        self.emit(Op::MakeInstance(desc_idx), line); // pops the fields → [.., src, newInstance]
        self.emit(Op::SetLocal(src_slot), line); // collapse newInstance over the scratch → [.., newInstance]
        Ok(())
    }
}
