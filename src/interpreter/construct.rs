//! Tree-walking interpreter — construct (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;
use std::collections::HashSet;

/// DEC-572 (plan row 4e): `class -> property -> (get origin, set origin)` for every INHERITED hook
/// accessor — the class whose hook body runs, from the shared `ast::class_hook_origins`. A class's
/// own (or `use`d-trait) hooks are absent: the direct lookup finds them. Nested `&str`-keyed maps so
/// the fallback on every plain field read allocates nothing.
pub(super) type HookOrigins = HashMap<String, HashMap<String, (Option<String>, Option<String>)>>;

pub(super) fn hook_origin_table(program: &Program) -> HookOrigins {
    let mut out: HookOrigins = HashMap::new();
    for ((class, accessor), (origin, _)) in crate::ast::class_hook_origins(program).0 {
        if origin == class {
            continue;
        }
        let (prop, is_get) = match accessor.strip_suffix("$get") {
            Some(p) => (p.to_string(), true),
            None => (accessor.trim_end_matches("$set").to_string(), false),
        };
        let slot = out.entry(class).or_default().entry(prop).or_default();
        *(if is_get { &mut slot.0 } else { &mut slot.1 }) = Some(origin);
    }
    out
}

impl<'c> Interp<'c> {
    /// The ordered constructor plan `class_name` runs (M-RT S6c.2) — mirrors `ast::ctor_plan`: its own
    /// ctor if declared, else (single inheritance) the parent's plan, else (multiple inheritance) every
    /// parent's plan concatenated in `extends` order. Empty when no own/inherited ctor applies. Each
    /// `(params, body)` is cloned so `construct` can run it with the instance live.
    pub(super) fn ctor_plan(&self, class_name: &str) -> Vec<(Vec<CtorParam>, Vec<Stmt>)> {
        self.ctor_plan_above(class_name, &mut HashSet::new())
    }

    /// `none` holds the classes known to run no constructor, walked once.
    fn ctor_plan_above(
        &self,
        class_name: &str,
        none: &mut HashSet<String>,
    ) -> Vec<(Vec<CtorParam>, Vec<Stmt>)> {
        if none.contains(class_name) {
            return Vec::new();
        }
        let Some(class) = self.classes.get(class_name) else {
            return Vec::new();
        };
        if let Some(parts) = class.members.iter().find_map(|m| match m {
            ClassMember::Constructor { params, body, .. } => Some((params.clone(), body.clone())),
            _ => None,
        }) {
            return vec![parts];
        }
        // M-RT S8 (T3): a `use`d trait's constructor becomes the class's ctor, winning over a parent
        // ctor (PHP P2). Trait members live in `self.classes` under the trait name (synthetic decl).
        // Mirrors `ast::ctor_plan`; the checker rejects two unresolved trait ctors.
        if let Some(tc) = class.uses.iter().find_map(|u| {
            self.classes.get(&u.name).and_then(|t| {
                t.members.iter().find_map(|m| match m {
                    ClassMember::Constructor { params, body, .. } => {
                        Some((params.clone(), body.clone()))
                    }
                    _ => None,
                })
            })
        }) {
            return vec![tc];
        }
        let mut plan = Vec::new();
        for p in &class.extends {
            plan.extend(self.ctor_plan_above(p, none));
        }
        if plan.is_empty() {
            none.insert(class_name.to_string());
        }
        plan
    }

    /// Construct a class instance. Applies constructor *promotion* at runtime
    /// (EV-4): each promoted ctor param (carrying a visibility modifier) becomes a
    /// field. Required for the §6 empty-body constructor to populate `name`.
    pub(super) fn construct(&mut self, class_name: &str, args: Vec<Value>) -> R<Value> {
        debug_assert!(
            self.classes.contains_key(class_name),
            "caller checked the class exists"
        );
        // M-RT S6c.2: a no-own-ctor class runs its inherited constructor *plan* — for single
        // inheritance the parent's ctor, for multiple inheritance every parent's in `extends` order.
        // The full args are the plan entries' params concatenated; each entry takes its slice.
        let plan = self.ctor_plan(class_name);
        // M-perf S1b: allocate with the class's shared slot layout (same source as the VM). A class
        // with no storage fields gets an empty layout (checker-unreachable miss → empty, EV-7).
        let layout = self
            .layouts
            .get(class_name)
            .cloned()
            .unwrap_or_else(|| crate::value::ClassLayout::new(vec![]));
        crate::value::alloc::note_object(layout.len());
        let inst = Instance::new(class_name.into(), layout);
        for (field, v) in self.field_constants.get(class_name).into_iter().flatten() {
            inst.set_field(field, v.clone());
        }
        let total: usize = plan.iter().map(|(p, _)| p.len()).sum();
        if plan.is_empty() {
            if !args.is_empty() {
                return rt(format!("`{class_name}` has no constructor but got args"));
            }
            // A no-constructor class still runs its expression field initializers (Feature B).
            let rc = Rc::new(inst);
            self.run_field_inits(&rc)?;
            return Ok(Value::Instance(rc));
        }
        if args.len() != total {
            return rt(format!(
                "constructor of `{class_name}` expects {total} args, got {}",
                args.len()
            ));
        }
        let promoted = |p: &CtorParam| p.modifiers.iter().any(|m| m.is_member_visibility());
        // Promote every promoted param across the whole plan first (before any body runs), matching the
        // VM's `MakeInstance` populating all fields up front — so a parent body can read a field a later
        // parent promotes, identically on both backends. We still solely own `inst`, so `get_mut` skips
        // the runtime borrow.
        let mut offset = 0;
        for (params, _) in &plan {
            for (i, p) in params.iter().enumerate() {
                if promoted(p) {
                    inst.set_field(&p.name, args[offset + i].clone());
                }
            }
            offset += params.len();
        }
        // Share one `Rc` between the `this` receiver and the returned instance (M2 P5a). Then run each
        // plan entry's body in order with its param slice + `this` in scope. Bodies cannot change the
        // result (a ctor body's return is discarded); their side effect is field initialization.
        let rc = Rc::new(inst);
        // DEC-571 (SET-HOOK-DURING-CONSTRUCTION): a promoted param whose name has a set hook on the
        // runtime class (a subclass re-declaring the field with a hook, or inheriting one) goes
        // through that setter, as PHP's promotion assignment does, after every promotion and before
        // the initializers and bodies. The VM's constructor emits the same calls in the same order.
        let mut offset = 0;
        for (params, _) in &plan {
            for (i, p) in params.iter().enumerate() {
                if promoted(p) {
                    self.run_hook_set(&rc, &p.name, args[offset + i].clone())?;
                }
            }
            offset += params.len();
        }
        // Feature B: evaluate expression field initializers per-instance, in declaration order, after
        // promotion and BEFORE any constructor body — so an initializer reads `this` (promoted params
        // + an earlier-initialized sibling) and the ctor body may still override the result.
        self.run_field_inits(&rc)?;
        let ctor = format!("{}::new", rc.class);
        let mut offset = 0;
        for (params, body) in &plan {
            let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
            let slice = args[offset..offset + params.len()].to_vec();
            offset += params.len();
            self.run_call(
                &ctor,
                &names,
                body,
                slice,
                Some(Value::Instance(rc.clone())),
                Some(rc.class.as_ref()),
                false, // constructors are never `#[UncheckedOverflow]` (free-function-only attribute)
            )?;
        }
        Ok(Value::Instance(rc))
    }

    /// Evaluate `rc`'s expression field initializers (Feature B) in declaration order, each with `this`
    /// bound to `rc`, setting the field as it goes — so a later initializer reads an earlier one via
    /// `this`. Shared by the constructor and no-constructor construction paths. The ordered list comes
    /// from the shared `ast::field_initializers` (base-first across ancestors), so every backend sets
    /// the same fields to the same values.
    pub(super) fn run_field_inits(&mut self, rc: &Rc<Instance>) -> R<()> {
        if let Some(inits) = self.field_inits.get(&*rc.class).cloned() {
            for (fname, init) in &inits {
                let v = self.run_hook_get(Value::Instance(rc.clone()), init)?;
                // DEC-571: an initializer is a construction-time write, so a set hook runs for it.
                if !self.run_hook_set(rc, fname, v.clone())? {
                    rc.set_field(fname, v);
                }
            }
        }
        Ok(())
    }

    /// The cloned `get` expression of a property hook `class.name`, if the class declares one with a
    /// `get` (M-mut.7b). `None` if there is no such hook or it is write-only.
    pub(super) fn hook_get(&self, class: &str, name: &str) -> Option<Expr> {
        self.own_hook_get(class, name).or_else(|| {
            let origin = self.hook_origins.get(class)?.get(name)?.0.as_deref()?;
            self.own_hook_get(origin, name)
        })
    }

    /// [`Self::hook_get`] on `class` itself and its `use`d traits only (DEC-572: the inherited case
    /// goes through [`HookOrigins`]; an origin that is a shadowing stored field finds nothing here).
    fn own_hook_get(&self, class: &str, name: &str) -> Option<Expr> {
        let decl = self.classes.get(class)?;
        let own = decl.members.iter().find_map(|m| match m {
            ClassMember::Hook {
                name: n,
                get: Some(g),
                ..
            } if n == name => Some(g.clone()),
            _ => None,
        });
        // M-RT S8 (T4): fall back to a `use`d trait's hook (trait members live under the trait name).
        own.or_else(|| {
            decl.uses
                .iter()
                .find_map(|u| self.own_hook_get(&u.name, name))
        })
    }

    /// The cloned `set` parameter + block of a property hook `class.name`, if the class declares or
    /// inherits one with a `set` (M-mut.7b; DEC-572), with the class whose hook it is — the setter's
    /// class context, as an inherited method runs with its declaring class. `None` if read-only.
    pub(super) fn hook_set(
        &self,
        class: &str,
        name: &str,
    ) -> Option<(String, crate::ast::Param, Vec<Stmt>)> {
        let own = |c: &str| {
            self.own_hook_set(c, name)
                .map(|(p, b)| (c.to_string(), p, b))
        };
        own(class).or_else(|| own(self.hook_origins.get(class)?.get(name)?.1.as_deref()?))
    }

    fn own_hook_set(&self, class: &str, name: &str) -> Option<(crate::ast::Param, Vec<Stmt>)> {
        let decl = self.classes.get(class)?;
        let own = decl.members.iter().find_map(|m| match m {
            ClassMember::Hook {
                name: n,
                set: Some(s),
                ..
            } if n == name => Some(s.clone()),
            _ => None,
        });
        // M-RT S8 (T4): fall back to a `use`d trait's hook.
        own.or_else(|| {
            decl.uses
                .iter()
                .find_map(|u| self.own_hook_set(&u.name, name))
        })
    }

    /// Whether the running body is `name`'s own hook on this very object, where `name` is the stored value
    /// (DEC-608). A function the hook calls runs one level deeper and sees the hook again, as in PHP.
    pub(super) fn in_own_hook(&self, inst: &Rc<Instance>, name: &str) -> bool {
        self.own_hook.as_ref().is_some_and(|(depth, on, hook)| {
            *depth == self.depth && Rc::ptr_eq(on, inst) && hook == name
        })
    }

    /// Run `rc`'s runtime-class set hook for `name` with `v`, if it has one (DEC-571); `Ok(false)` when
    /// it has none or its own body writes, the caller then writes the slot (or, at construction,
    /// already did).
    pub(super) fn run_hook_set(&mut self, rc: &Rc<Instance>, name: &str, v: Value) -> R<bool> {
        let Some((cls, p, body)) = self.hook_set(&rc.class, name) else {
            return Ok(false);
        };
        if self.in_own_hook(rc, name) {
            return Ok(false);
        }
        let running = Some((self.depth + 1, rc.clone(), name.to_string()));
        let outer = std::mem::replace(&mut self.own_hook, running);
        // Mirror the VM's synthetic hook-setter name for trace parity.
        let setter = format!("{}::{name}$set", rc.class);
        let done = self.run_call(
            &setter,
            &[p.name],
            &body,
            vec![v],
            Some(Value::Instance(rc.clone())),
            Some(cls.as_str()),
            false, // a property hook setter is a method — never `#[UncheckedOverflow]`
        );
        self.own_hook = outer;
        done?;
        Ok(true)
    }

    /// Run the `get` expression of `name`'s hook on `inst`.
    pub(super) fn run_own_get(&mut self, inst: Rc<Instance>, name: &str, get: &Expr) -> R<Value> {
        let running = Some((self.depth + 1, inst.clone(), name.to_string()));
        let outer = std::mem::replace(&mut self.own_hook, running);
        let value = self.run_hook_get(Value::Instance(inst), get);
        self.own_hook = outer;
        value
    }

    /// What an error nobody caught says ([`crate::value::faults::uncaught`]), a `message` hook included.
    pub(super) fn uncaught(&mut self, thrown: &Value) -> String {
        if let Value::Instance(inst) = thrown {
            if let Some(get) = self.hook_get(&inst.class, "message") {
                if let Ok(Value::Str(text)) = self.run_hook_get(thrown.clone(), &get) {
                    return faults::uncaught_as(&inst.class, &text);
                }
            }
        }
        faults::uncaught(thrown)
    }

    /// [`Self::uncaught`] with the trace of the throw.
    pub(super) fn uncaught_diagnostic(&mut self, thrown: &Value) -> Diagnostic {
        let frames = self.snapshot_frames();
        Diagnostic::runtime(self.uncaught(thrown)).with_frames(frames)
    }

    /// Evaluate a property hook's `get` expression with `this` bound to the receiver, in a fresh
    /// frame (M-mut.7b) — the value-returning analogue of `run_call`, but for an expression body.
    pub(super) fn run_hook_get(&mut self, recv: Value, get: &Expr) -> R<Value> {
        if self.depth >= crate::limits::MAX_CALL_DEPTH {
            return rt(faults::FAULT_STACK_OVERFLOW);
        }
        crate::value::alloc::round().or_else(rt)?;
        self.depth += 1;
        let saved_frame = std::mem::replace(&mut self.frame, CallScopes::new());
        let saved_this = self.this.replace(recv);
        // It is not written in the function that reads the property or makes the object.
        let saved_unchecked = std::mem::replace(&mut self.cur_unchecked, false);
        let result = self.eval(get);
        self.cur_unchecked = saved_unchecked;
        self.frame = saved_frame;
        self.this = saved_this;
        self.depth -= 1;
        result
    }
}
