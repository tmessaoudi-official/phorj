//! PHP transpiler — the synthetic `__construct` of a class built from its constructor *plan*
//! (`ast::ctor_plan`): a decomposed concrete class and a multi-parent subclass, whose fields live in
//! `use`d traits as plain properties, so promotion cannot be used.

use super::ctor_emit::witness_kept;
use super::*;

/// The private PHP method holding entry `k`'s body of `class`'s constructor plan (a qualified class
/// name is spelled with `_`, as `init_chain::init_method` spells it).
fn ctor_method(class: &str, k: usize) -> String {
    let safe: String = class
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    format!("__phorj_ctor_{safe}_{k}")
}

impl Transpiler {
    /// M-RT S6c.2b: emit an explicit-assignment `__construct` from a class's constructor plan. Params
    /// are the plan entries' params concatenated; the body sets each promoted param (`$this->p = $p;`)
    /// then runs the initializer set, then each entry's body, in order — the interpreter's and the
    /// VM's order (promote all, initialize, run bodies). Emits nothing for an empty plan with no
    /// initializers.
    ///
    /// CTOR-PLAN-SHARED-SCOPE: with two or more entries, each entry's body is its own
    /// `private function __phorj_ctor_<Class>_<k>(<its params>): void`, called in plan order, so it
    /// sees only its own parameters and locals and an early `return` ends that body alone — the
    /// interpreter runs each entry as its own call. A parameter name two entries share is renamed
    /// `__phorj_ctor<k>_<name>` in `__construct` (PHP refuses a repeated parameter name).
    pub(super) fn emit_synth_construct(
        &mut self,
        c: &ClassDecl,
        program: &Program,
    ) -> Result<(), String> {
        let plan = crate::ast::ctor_plan(program, &c.name);
        if plan.is_empty() && !self.inits_needed(&c.name) {
            return Ok(());
        }
        if plan.len() < 2 {
            return self.emit_inline_construct(c, &plan);
        }
        // The `__construct` name of entry k's parameter: its own name unless another entry repeats it.
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for (ps, _) in &plan {
            for p in ps.iter() {
                *seen.entry(p.name.as_str()).or_default() += 1;
            }
        }
        let outer = |k: usize, name: &str| -> String {
            if seen.get(name).copied().unwrap_or(0) > 1 {
                format!("__phorj_ctor{k}_{name}")
            } else {
                name.to_string()
            }
        };
        let params: Vec<String> = plan
            .iter()
            .enumerate()
            .flat_map(|(k, (ps, _))| ps.iter().map(move |p| (k, p)))
            .map(|(k, p)| format!("{} ${}", self.emit_type(&p.ty), outer(k, &p.name)))
            .collect();
        self.line(&format!(
            "public function __construct({}) {{",
            params.join(", ")
        ));
        self.indent += 1;
        for (k, (_, body)) in plan.iter().enumerate() {
            for w in body.iter().filter_map(witness_kept) {
                self.line(&format!("$this->{w} = ${};", outer(k, w)));
            }
        }
        for (k, (ps, _)) in plan.iter().enumerate() {
            for p in ps.iter().filter(|p| is_promoted(&p.modifiers)) {
                self.line(&format!("$this->{} = ${};", p.name, outer(k, &p.name)));
            }
        }
        self.emit_inits_call(&c.name); // the chain, through `__phorj_inits` (DEC-575)
        for (k, (ps, body)) in plan.iter().enumerate() {
            if body.is_empty() {
                continue;
            }
            let args: Vec<String> = ps
                .iter()
                .map(|p| format!("${}", outer(k, &p.name)))
                .collect();
            self.line(&format!(
                "$this->{}({});",
                ctor_method(&c.name, k),
                args.join(", ")
            ));
        }
        self.indent -= 1;
        self.line("}");
        for (k, (ps, body)) in plan.iter().enumerate() {
            if body.is_empty() {
                continue;
            }
            let params: Vec<String> = ps
                .iter()
                .map(|p| format!("{} ${}", self.emit_type(&p.ty), p.name))
                .collect();
            self.line(&format!(
                "private function {}({}): void {{",
                ctor_method(&c.name, k),
                params.join(", ")
            ));
            self.indent += 1;
            self.push_scope();
            for p in ps.iter() {
                self.declare(&p.name);
                self.declare_kind(&p.name, kind_of_type(&p.ty)); // UNTYPED-CHECKED-OPERAND
            }
            for s in body.iter().filter(|s| witness_kept(s).is_none()) {
                self.emit_stmt(s)?;
            }
            self.pop_scope();
            self.indent -= 1;
            self.line("}");
        }
        Ok(())
    }

    /// A plan of at most one entry: its body runs inline in `__construct`, after promotion and the
    /// initializers.
    fn emit_inline_construct(
        &mut self,
        c: &ClassDecl,
        plan: &[(Vec<CtorParam>, Vec<Stmt>)],
    ) -> Result<(), String> {
        let params: Vec<String> = plan
            .iter()
            .flat_map(|(ps, _)| ps.iter())
            .map(|p| format!("{} ${}", self.emit_type(&p.ty), p.name))
            .collect();
        self.line(&format!(
            "public function __construct({}) {{",
            params.join(", ")
        ));
        self.indent += 1;
        self.push_scope();
        for (ps, _) in plan {
            for p in ps {
                self.declare(&p.name);
                self.declare_kind(&p.name, kind_of_type(&p.ty)); // UNTYPED-CHECKED-OPERAND
            }
        }
        // The native order (plan row 4c item 4): every promoted param, then the initializer set
        // (`ast::field_initializers`), then the body.
        for (_, body) in plan {
            for w in body.iter().filter_map(witness_kept) {
                self.line(&format!("$this->{w} = ${w};"));
            }
        }
        for (ps, _) in plan {
            for p in ps {
                if is_promoted(&p.modifiers) {
                    self.line(&format!("$this->{0} = ${0};", p.name));
                }
            }
        }
        self.emit_inits_call(&c.name); // the chain, through `__phorj_inits` (DEC-575)
        for (_, body) in plan {
            for s in body.iter().filter(|s| witness_kept(s).is_none()) {
                self.emit_stmt(s)?;
            }
        }
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
}
