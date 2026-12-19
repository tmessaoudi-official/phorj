//! Tree-walking interpreter — call (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;

impl<'c> Interp<'c> {
    pub(super) fn eval_call(&mut self, callee: &Expr, args: &[Expr]) -> R<Value> {
        // method call: `object.name(args)`
        if let Expr::Member {
            object, name, safe, ..
        } = callee
        {
            // Namespaced native call: `console.println(x)` — a member call whose head is an imported
            // module qualifier, not a value (M3 Wave 1). Locals-first: an identifier bound as a
            // variable is a method receiver; only an *unbound* identifier can be a qualifier.
            // Resolution is import-map-first with a Native-excluded leaf fallback
            // (`native::index_of_qualified`): the DEC-277 preludes import their raw natives under
            // an alias, and a prelude class (`Uri`, `Connection`) must never leaf-capture its
            // same-leaf `Core.Native.*` module.
            // The native's `eval` is shared verbatim with the VM (structural parity).
            if !*safe {
                if let Expr::Ident(q, _) = &**object {
                    if self.frame.lookup(q).is_none() {
                        if let Some(idx) = crate::native::index_of_qualified(&self.imports, q, name)
                        {
                            let argv = self.eval_args(args)?;
                            // The native reports failures as a plain `String` (the backend-shared
                            // contract); lift it into the interpreter's runtime `Signal`. A
                            // higher-order native (`List.map`/etc.) is handed an invoker that runs a
                            // closure argument via `call_closure` — the same body the VM drives with
                            // its re-entrant `call_closure_value` (structural parity, M-RT S7b-3).
                            let result = match crate::native::registry()[idx].eval {
                                crate::native::NativeEval::Pure(f) => f(&argv, &mut self.out),
                                crate::native::NativeEval::HigherOrder(f) => {
                                    // The shared invoker hands args as a borrowed SLICE (no
                                    // allocation on the VM's side); the tree-walker's `call_closure`
                                    // consumes an owned `Vec`, so it pays the one allocation it always
                                    // did. The oracle is not the perf target — parity is.
                                    let mut invoke = |fv: &Value, cargs: &[Value]| match fv {
                                        Value::Closure(rc) => {
                                            match self.call_closure(rc.clone(), cargs.to_vec()) {
                                                Ok(v) => Ok(v),
                                                // A `throw` inside a closure passed to the native
                                                // can't cross the `Result<_, String>` boundary as a
                                                // value — stash it and signal via the sentinel, then
                                                // rebuild the `Throw` once the native returns.
                                                Err(Signal::Throw(v)) => {
                                                    self.pending_throw = Some(v);
                                                    Err(THROW_SENTINEL.to_string())
                                                }
                                                Err(other) => Err(signal_msg(other)),
                                            }
                                        }
                                        v => Err(format!(
                                            "cannot call {} as a function",
                                            v.type_name()
                                        )),
                                    };
                                    f(&argv, &mut invoke)
                                }
                                // Reflection natives read the precomputed class hierarchy.
                                crate::native::NativeEval::Reflective(f) => {
                                    f(&argv, &self.class_tables)
                                }
                                // Capturing native (`Output.capture`, DEC-220-S3): run the zero-arg
                                // closure and hand its diverted output back as a `String`. The invoker
                                // records the output length, runs the closure (whose `Output.*` appends
                                // to `self.out`), then `split_off`s exactly that suffix — the one place
                                // that holds both `out` and the closure runner. Throw handling mirrors
                                // the higher-order arm (sentinel + `pending_throw`).
                                crate::native::NativeEval::Capturing(f) => {
                                    let mut capture = |fv: &Value| match fv {
                                        Value::Closure(rc) => {
                                            let start = self.out.len();
                                            match self.call_closure(rc.clone(), Vec::new()) {
                                                Ok(_) => Ok(self.out.split_off(start)),
                                                Err(Signal::Throw(v)) => {
                                                    self.pending_throw = Some(v);
                                                    Err(THROW_SENTINEL.to_string())
                                                }
                                                Err(other) => Err(signal_msg(other)),
                                            }
                                        }
                                        v => Err(format!(
                                            "cannot call {} as a function",
                                            v.type_name()
                                        )),
                                    };
                                    f(&argv, &mut capture)
                                }
                            };
                            return match result {
                                Ok(v) => Ok(v),
                                Err(msg) => {
                                    // Reconstruct a throw that unwound out of a higher-order native.
                                    if msg == THROW_SENTINEL {
                                        if let Some(v) = self.pending_throw.take() {
                                            return Err(Signal::Throw(v));
                                        }
                                    }
                                    rt(msg)
                                }
                            };
                        }
                    }
                }
            }
            // Built-in concurrency static `Channel.new()` (M6 W4): `Channel` is a reserved type name,
            // not a value/class — intercept before the class-static path. A fresh empty shared FIFO
            // (args empty, checker-enforced).
            if !*safe {
                if let Expr::Ident(h, _) = &**object {
                    if h == "Channel" && name == "create" && self.frame.lookup(h).is_none() {
                        let id = self.coop.borrow_mut().sched.new_channel();
                        return Ok(Value::Channel(
                            id,
                            Rc::new(std::cell::RefCell::new(std::collections::VecDeque::new())),
                        ));
                    }
                }
            }
            // DEC-302 enum static methods `Enum.cases()` / `Enum.from(x)` / `Enum.tryFrom(x)`: the head
            // is an enum name (not a value binding). Intercepted before the class-static and
            // instance paths (an enum is not a class). The checker has validated arity/backing.
            if !*safe {
                if let Expr::Ident(en, _) = &**object {
                    if self.frame.lookup(en).is_none()
                        && self.enum_variants.contains_key(en)
                        && matches!(name.as_str(), "cases" | "from" | "tryFrom")
                    {
                        let argv = self.eval_args(args)?;
                        return self.eval_enum_static(en, name, argv);
                    }
                }
            }
            // DEC-329.3: qualified enum-variant construction `Enum.Variant(args)` — the canonical
            // form `qualify_variants` produces for EVERY variant construction, so the owning enum
            // is explicit here (never the bare `variants` map's last-declaration-wins pick, which
            // is ambiguous when two enums share a variant name). After the enum statics
            // (`cases`/`from`/`tryFrom` are checker-reserved, never variant names).
            if !*safe {
                if let Expr::Ident(en, _) = &**object {
                    if self.frame.lookup(en).is_none() {
                        if let Some(&(_, arity)) = self
                            .enum_variants
                            .get(en)
                            .and_then(|vs| vs.iter().find(|(v, _)| v == name))
                        {
                            let argv = self.eval_args(args)?;
                            if argv.len() != arity {
                                return rt(format!(
                                    "variant `{name}` expects {arity} args, got {}",
                                    argv.len()
                                ));
                            }
                            return Ok(Value::Enum(Rc::new(EnumVal {
                                ty: en.as_str().into(),
                                variant: name.as_str().into(),
                                payload: crate::value::Payload::from_vec(argv),
                            })));
                        }
                    }
                }
            }
            // Static method call `ClassName.method(args)` (slice B0): the head is a class name, not a
            // value binding. Resolved before the instance-method path (the checker guarantees the
            // method exists and is static). No receiver.
            if !*safe {
                if let Expr::Ident(cls, _) = &**object {
                    if self.frame.lookup(cls).is_none() && self.classes.contains_key(cls) {
                        let argv = self.eval_args(args)?;
                        return self.call_static_method(cls, name, argv);
                    }
                }
            }
            let recv = self.eval(object)?;
            if *safe && matches!(recv, Value::Null) {
                // `o?.m(args)` on a null receiver short-circuits: args are NOT evaluated.
                return Ok(Value::Null);
            }
            let argv = self.eval_args(args)?;
            return self.call_method(recv, name, argv);
        }
        if let Expr::Ident(name, _) = callee {
            // Fault intrinsics (M-faults 2a) — `panic`/`todo`/`unreachable` always fault; `assert`
            // faults iff its condition is false. The message is single-sourced on `FaultMsg::message`
            // so it is byte-identical to the VM's `Op::Fault`.
            use crate::chunk::FaultMsg;
            match name.as_str() {
                "panic" => return rt(FaultMsg::Panic(lit_msg(args.first())).message()),
                "todo" => return rt(FaultMsg::Todo.message()),
                "unreachable" => return rt(FaultMsg::Unreachable.message()),
                "assert" => {
                    let cond = self.eval(&args[0])?;
                    if !matches!(cond, Value::Bool(true)) {
                        return rt(FaultMsg::Assert(lit_msg(args.get(1))).message());
                    }
                    return Ok(Value::Unit);
                }
                _ => {}
            }
            let argv = self.eval_args(args)?;
            if let Some(set) = self.funcs.get(name).cloned() {
                let f = self.select_free_overload(name, &set, &argv)?;
                if argv.len() != f.params.len() {
                    return rt(format!(
                        "`{name}` expects {} args, got {}",
                        f.params.len(),
                        argv.len()
                    ));
                }
                let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
                let unchecked = super::attrs_unchecked(&f.attrs);
                return self.run_call(&f.name, &names, &f.body, argv, None, None, unchecked);
            }
            // A class before a variant (VARIANT-SHADOWS-CLASS): every variant the checker resolves arrives
            // qualified (`qualify_variants`), so a bare name that is also a class is the class the checker chose.
            if self.classes.contains_key(name) {
                return self.construct(name, argv);
            }
            if let Some((enum_name, arity)) = self.variants.get(name).cloned() {
                if argv.len() != arity {
                    return rt(format!(
                        "variant `{name}` expects {arity} args, got {}",
                        argv.len()
                    ));
                }
                return Ok(Value::Enum(Rc::new(EnumVal {
                    ty: enum_name.as_str().into(),
                    variant: name.as_str().into(),
                    payload: crate::value::Payload::from_vec(argv),
                })));
            }
            // The name might be a local variable holding a closure value (e.g. `var f = fn…`).
            if let Some(Value::Closure(rc)) = self.frame.lookup(name).cloned() {
                return self.call_closure(rc, argv);
            }
            return rt(format!("`{name}` is not a function, variant, or class"));
        }
        // Generic callee: evaluate the callee expression and dispatch on the resulting value.  This
        // path handles complex callee expressions (e.g. a method returning a closure).  Callee is
        // evaluated first (matching normal evaluation order), then arguments.
        let callee_val = self.eval(callee)?;
        let argv = self.eval_args(args)?;
        match callee_val {
            Value::Closure(rc) => self.call_closure(rc, argv),
            other => rt(format!("cannot call a value of type {}", other.type_name())),
        }
    }

    /// Select the overload of free function `name` to run for `argv` (M-RT dynamic dispatch). A
    /// single-overload set is returned directly; otherwise the most-specific match by the runtime
    /// argument types wins. The same selection runs in the VM (`dispatch::select_overload` over the
    /// same `ParamKind`s), so interp/VM pick the same body. An ambiguous or unmatched call faults
    /// with a byte-identical message.
    pub(super) fn select_free_overload(
        &self,
        name: &str,
        set: &[FunctionDecl],
        argv: &[Value],
    ) -> R<FunctionDecl> {
        if set.len() == 1 {
            return Ok(set[0].clone());
        }
        let candidates: Vec<Vec<crate::dispatch::ParamKind>> = set
            .iter()
            .map(|f| {
                f.params
                    .iter()
                    .map(|p| crate::dispatch::param_kind(&p.ty))
                    .collect()
            })
            .collect();
        match crate::dispatch::select_overload(&candidates, argv, &self.class_implements) {
            Ok(i) => Ok(set[i].clone()),
            Err(crate::dispatch::SelectErr::Ambiguous) => {
                rt(format!("ambiguous overloaded call to `{name}`"))
            }
            Err(crate::dispatch::SelectErr::NoMatch) => rt(format!(
                "no overload of `{name}` matches the argument types"
            )),
        }
    }

    /// Execute a closure value with the supplied arguments.
    pub(super) fn call_closure(&mut self, closure: Rc<ClosureData>, args: Vec<Value>) -> R<Value> {
        match &*closure {
            ClosureData::Tree {
                params,
                body,
                env,
                this_capture,
                class_capture,
                ..
            } => {
                if args.len() != params.len() {
                    return rt(format!(
                        "lambda expects {} arg(s), got {}",
                        params.len(),
                        args.len()
                    ));
                }
                let receiver = (this_capture.clone(), class_capture.clone());
                self.call_tree_closure(params, body, env, receiver, args)
            }
            ClosureData::Named(name) => {
                // A first-class named-function value never refers to an overloaded function
                // (`E-OVERLOAD-FN-VALUE`), so the set has exactly one member.
                let f = match self.funcs.get(name).and_then(|v| v.first()).cloned() {
                    Some(f) => f,
                    None => return rt(format!("function `{name}` not found")),
                };
                if args.len() != f.params.len() {
                    return rt(format!(
                        "`{name}` expects {} args, got {}",
                        f.params.len(),
                        args.len()
                    ));
                }
                let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
                // A closure over a named `#[UncheckedOverflow]` free function must wrap on this leg too (byte-
                // identity with the VM, which reads the callee's fn flag); a plain lambda has no attrs.
                let unchecked = super::attrs_unchecked(&f.attrs);
                self.run_call(&f.name, &names, &f.body, args, None, None, unchecked)
            }
            ClosureData::Byte { .. } => {
                // A VM-compiled closure that somehow ended up in the tree-walker is a compiler
                // bug — surface a clean runtime error rather than panicking.
                rt("internal error: VM closure reached the tree-walking interpreter")
            }
        }
    }

    /// Core tree-closure call: saves the current frame, populates captured env + params,
    /// runs the body, then restores the frame. `this` is the closure's captured receiver
    /// (`this_capture`) — `None` unless the lambda referenced `this` (Phase 1 closures slice).
    pub(super) fn call_tree_closure(
        &mut self,
        params: &[Param],
        body: &LambdaBody,
        env: &[(String, Value)],
        (this_capture, class_capture): (Option<Value>, Option<String>),
        args: Vec<Value>,
    ) -> R<Value> {
        if self.depth >= crate::limits::MAX_CALL_DEPTH {
            return rt(faults::FAULT_STACK_OVERFLOW);
        }
        self.depth += 1;
        let saved_frame = std::mem::replace(&mut self.frame, CallScopes::new());
        // Restore the captured receiver (if any) as `this` for the duration of the body.
        let saved_this = std::mem::replace(&mut self.this, this_capture);
        // ... and its lexical class, which `parent` resolves against (`None` when the body uses neither).
        let saved_class = std::mem::replace(&mut self.cur_class, class_capture);
        // Inject captured environment first so params can shadow captures of the same name.
        for (k, v) in env {
            self.frame.declare(k, v.clone());
        }
        for (p, a) in params.iter().zip(args) {
            self.frame.declare(&p.name, a);
        }
        let result = match body {
            // Expression body: the evaluated result IS the return value.
            LambdaBody::Expr(e) => self.eval(e),
            LambdaBody::Block(stmts) => {
                // Statement-body lambdas land in Task 6; for now the parser rejects them, but the
                // enum variant exists.  Guard here so a future `Byte` path can't hit it silently.
                let r = self.exec_stmts(stmts);
                match r {
                    Ok(()) => Ok(Value::Unit),
                    Err(Signal::Return(v)) => Ok(v),
                    Err(other) => Err(other),
                }
            }
        };
        self.frame = saved_frame;
        self.this = saved_this;
        self.cur_class = saved_class;
        self.depth -= 1;
        result
    }

    pub(super) fn eval_args(&mut self, args: &[Expr]) -> R<Vec<Value>> {
        let mut out = Vec::with_capacity(args.len());
        for a in args {
            out.push(self.eval(crate::ast::arg_value(a))?);
        }
        Ok(crate::ast::into_slot_order(args, out)) // DEC-643: run as written, pass by slot
    }

    /// `parent.m(args)` / `parent(A).m(args)` — super/parent dispatch (M-RT super/parent). Resolves the
    /// concrete `(declaring_class, method)` via the shared `ast::resolve_parent_method` against the
    /// **lexical** class of the currently-running body (`cur_class`), then runs that method's body
    /// **non-virtually** on the current receiver (`this`) — so an override calling `parent.m()` reaches
    /// the version it shadows, not itself. The compiler bakes the same target, so `interp ≡ VM`.
    pub(super) fn eval_parent_call(
        &mut self,
        ancestor: Option<&str>,
        method: &str,
        args: Vec<Value>,
    ) -> R<Value> {
        let lexical = match &self.cur_class {
            Some(c) => c.clone(),
            None => return rt("`parent` used outside a method"),
        };
        let recv = match &self.this {
            Some(v) => v.clone(),
            None => return rt("`parent` has no receiver"),
        };
        // Resolution always succeeds on a checked program (the checker reports every `E-PARENT-*`).
        let (decl, m) = match crate::ast::resolve_parent_method(
            &self.parent_parents,
            &self.parent_mro,
            &self.method_origins,
            &lexical,
            ancestor,
            method,
        ) {
            Ok(t) => t,
            Err(_) => return rt(format!("cannot resolve `parent.{method}()` in `{lexical}`")),
        };
        let candidates: Vec<FunctionDecl> = self
            .classes
            .get(&decl)
            .map(|class| {
                class
                    .members
                    .iter()
                    .filter_map(|mem| match mem {
                        ClassMember::Method(f) if f.name == m => Some(f.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let f = match candidates.len() {
            0 => return rt(format!("no method `{m}` on `{decl}`")),
            1 => candidates[0].clone(),
            _ => {
                let kinds: Vec<Vec<crate::dispatch::ParamKind>> = candidates
                    .iter()
                    .map(|f| {
                        f.params
                            .iter()
                            .map(|p| crate::dispatch::param_kind(&p.ty))
                            .collect()
                    })
                    .collect();
                match crate::dispatch::select_overload(&kinds, &args, &self.class_implements) {
                    Ok(i) => candidates[i].clone(),
                    Err(_) => return rt(format!("ambiguous overloaded call to `{m}`")),
                }
            }
        };
        let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
        let mname = format!("{decl}::{m}");
        self.run_call(
            &mname,
            &names,
            &f.body,
            args,
            Some(recv),
            Some(&decl),
            false,
        )
    }

    pub(super) fn call_method(&mut self, recv: Value, name: &str, args: Vec<Value>) -> R<Value> {
        // Built-in concurrency handle methods (M6 W4): `Channel<T>` send/recv, `Task<T>` join.
        // Synchronous-degenerate (step 2): recv-on-empty / join-on-incomplete fault — the fault
        // strings match the VM's `exec_op` exactly (interp ≡ VM + `agree_err` FaultKind parity).
        match &recv {
            Value::Channel(id, buf) => {
                return match name {
                    "send" => {
                        buf.borrow_mut()
                            .push_back(args.into_iter().next().expect("send arity checked"));
                        // Cooperative cutover (S4.3): wake the first task blocked receiving on this
                        // channel. A no-op when none is waiting or on the synchronous path (where a
                        // `recv`-on-empty faults instead of blocking, so the wait-list is always empty).
                        if self.coop_suspend.is_some() {
                            self.coop.borrow_mut().sched.on_send(*id);
                        }
                        Ok(Value::Unit)
                    }
                    // `recv` on an empty channel: the synchronous path faults; the cooperative path
                    // SUSPENDS the task (`Trap::Recv`) until a `send` on this channel wakes it, then
                    // retries — byte-identical interleaving to the VM (the shared `green::sched` kernel).
                    "receive" => loop {
                        let front = buf.borrow_mut().pop_front();
                        match front {
                            Some(v) => return Ok(v),
                            None => match self.coop_suspend {
                                Some(s) => {
                                    let frag = std::mem::take(&mut self.out);
                                    s.suspend(crate::green::sched::Trap::Recv(*id), frag);
                                }
                                None => return rt(faults::FAULT_CHANNEL_EMPTY.to_string()),
                            },
                        }
                    },
                    _ => rt(format!("`Channel<T>` has no method `{name}`")),
                };
            }
            Value::Task(id) => {
                return match name {
                    // `join` on an incomplete task: the synchronous path faults (the eager `spawn`
                    // already finished it); the cooperative path SUSPENDS (`Trap::Join`) until the
                    // target completes and the scheduler wakes this joiner, then reads its result.
                    "join" => loop {
                        let result = self.coop.borrow().results.get(id).cloned();
                        match result {
                            Some(v) => return Ok(v),
                            None => match self.coop_suspend {
                                Some(s) => {
                                    let frag = std::mem::take(&mut self.out);
                                    s.suspend(crate::green::sched::Trap::Join(*id), frag);
                                }
                                None => return rt(faults::FAULT_JOIN_INCOMPLETE.to_string()),
                            },
                        }
                    },
                    _ => rt(format!("`Task<T>` has no method `{name}`")),
                };
            }
            _ => {}
        }
        let inst = match recv {
            Value::Instance(inst) => inst,
            other => return rt(format!("cannot call `.{name}()` on {}", other.type_name())),
        };
        // M-RT S6/S6b: resolve the method through the shared dispatch table, which maps `(class, name)`
        // to the `(declaring_class, method)` it runs — already accounting for override, multi-parent
        // composition, diamond auto-merge, and `use`/`rename`/`exclude` resolution clauses. The
        // compiler pre-flattens the identical table into the VM's `methods` table, so interp/VM
        // dispatch to the same body. The candidates are that origin class's overloads of the resolved
        // method name (which differs from `name` only for a renamed alias).
        // The lexical (declaring) class of the resolved body — needed both to find the candidates and,
        // for M-RT super/parent, to resolve a `parent` call inside that body (lexical, not the
        // receiver's runtime class).
        let origin_class: Option<String> = self
            .method_origins
            .get(&(inst.class.to_string(), name.to_string()))
            .map(|(oc, _)| oc.clone());
        let candidates: Vec<FunctionDecl> = {
            let key = (inst.class.to_string(), name.to_string());
            match self.method_origins.get(&key) {
                Some((origin_class, origin_method)) => self
                    .classes
                    .get(origin_class)
                    .map(|class| {
                        class
                            .members
                            .iter()
                            .filter_map(|m| match m {
                                ClassMember::Method(f) if &f.name == origin_method => {
                                    Some(f.clone())
                                }
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                None => Vec::new(),
            }
        };
        let f = match candidates.len() {
            0 => return rt(format!("no method `{name}` on `{}`", inst.class)),
            1 => candidates[0].clone(),
            _ => {
                let kinds: Vec<Vec<crate::dispatch::ParamKind>> = candidates
                    .iter()
                    .map(|f| {
                        f.params
                            .iter()
                            .map(|p| crate::dispatch::param_kind(&p.ty))
                            .collect()
                    })
                    .collect();
                match crate::dispatch::select_overload(&kinds, &args, &self.class_implements) {
                    Ok(i) => candidates[i].clone(),
                    Err(crate::dispatch::SelectErr::Ambiguous) => {
                        return rt(format!("ambiguous overloaded call to `{name}`"))
                    }
                    Err(crate::dispatch::SelectErr::NoMatch) => {
                        return rt(format!(
                            "no overload of `{name}` matches the argument types"
                        ))
                    }
                }
            }
        };
        if args.len() != f.params.len() {
            return rt(crate::value::faults::method_arity(
                name,
                f.params.len(),
                args.len(),
            ));
        }
        let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
        let mname = format!("{}::{name}", inst.class);
        self.run_call(
            &mname,
            &names,
            &f.body,
            args,
            Some(Value::Instance(inst)),
            origin_class.as_deref(),
            false, // `#[UncheckedOverflow]` is free-function-only — a method is never unchecked
        )
    }

    /// `ClassName.method(args)` — a **static** method call. Resolved through the shared
    /// `method_origins` dispatch table (Statics-A, 2026-06-28), exactly like `call_method`, so an
    /// **inherited** or **trait** static resolves to its declaring class's body (the compiler's
    /// pre-flattened `methods` table dispatches interp/VM identically). The candidates are that
    /// origin class's `static` overloads of the resolved name; overload selection mirrors `call_method`.
    /// No receiver (`this = None`).
    pub(super) fn call_static_method(
        &mut self,
        cls: &str,
        name: &str,
        args: Vec<Value>,
    ) -> R<Value> {
        let candidates: Vec<FunctionDecl> = {
            let key = (cls.to_string(), name.to_string());
            match self.method_origins.get(&key) {
                Some((origin_class, origin_method)) => self
                    .classes
                    .get(origin_class)
                    .map(|class| {
                        class
                            .members
                            .iter()
                            .filter_map(|m| match m {
                                ClassMember::Method(f)
                                    if &f.name == origin_method
                                        && f.modifiers.contains(&crate::ast::Modifier::Static) =>
                                {
                                    Some(f.clone())
                                }
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                None => Vec::new(),
            }
        };
        let f = match candidates.len() {
            0 => return rt(format!("class `{cls}` has no static method `{name}`")),
            1 => candidates[0].clone(),
            _ => {
                let kinds: Vec<Vec<crate::dispatch::ParamKind>> = candidates
                    .iter()
                    .map(|f| {
                        f.params
                            .iter()
                            .map(|p| crate::dispatch::param_kind(&p.ty))
                            .collect()
                    })
                    .collect();
                match crate::dispatch::select_overload(&kinds, &args, &self.class_implements) {
                    Ok(i) => candidates[i].clone(),
                    Err(crate::dispatch::SelectErr::Ambiguous) => {
                        return rt(format!("ambiguous overloaded call to `{name}`"))
                    }
                    Err(crate::dispatch::SelectErr::NoMatch) => {
                        return rt(format!(
                            "no overload of `{name}` matches the argument types"
                        ))
                    }
                }
            }
        };
        if args.len() != f.params.len() {
            return rt(format!(
                "static method `{name}` expects {} args, got {}",
                f.params.len(),
                args.len()
            ));
        }
        let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
        let mname = format!("{cls}::{name}");
        self.run_call(&mname, &names, &f.body, args, None, Some(cls), false)
    }
}
