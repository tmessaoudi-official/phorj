//! The compile-time operand-type (`CTy`) resolver + static/const/hook lookups. ⚠ CTy-
//! operand trap (Invariant 7): un-rejecting an operand expression form REQUIRES an arm here.

use super::*;

impl Compiler<'_> {
    /// DEC-302: the contiguous `enum_descs` range `(start, count)` for enum `name` (`None` when not
    /// a declared enum). Variants are emitted contiguously per enum (drives `cases()`/`EnumFrom`).
    pub(in crate::compiler) fn enum_desc_range(&self, name: &str) -> Option<(usize, usize)> {
        let start = self.enum_descs.iter().position(|d| d.ty.as_ref() == name)?;
        let count = self.enum_descs[start..]
            .iter()
            .take_while(|d| d.ty.as_ref() == name)
            .count();
        Some((start, count))
    }

    /// DEC-302: the operand `CTy` of a backed enum's `.value` (`Int`/`Str`), else `None` — lets
    /// `s.value` / `from(x).value` specialize as an operand (Invariant 7).
    pub(in crate::compiler) fn enum_backing_cty(&self, name: &str) -> Option<CTy> {
        self.enum_descs
            .iter()
            .find(|d| d.ty.as_ref() == name && d.backing.is_some())
            .and_then(|d| d.backing.as_ref())
            .map(|v| match v {
                Value::Int(_) => CTy::Int,
                Value::Str(_) => CTy::Str,
                _ => CTy::Other,
            })
    }

    /// DEC-302: `true` when `object` is a backed-enum-typed receiver (`object.value` lowers to
    /// `Op::EnumValue`, not `GetField`); `CTy::Class(name)` disambiguated by `enum_backing_cty`.
    pub(in crate::compiler) fn is_backed_enum_receiver(&self, object: &Expr) -> bool {
        matches!(self.ctype(object), Ok(CTy::Class(n)) if self.enum_backing_cty(&n).is_some())
    }

    /// Infer whether an arithmetic operand is int- or float-typed, to pick the specialized op
    /// (P2-6). Only reached for `+ - * / %` operands (checker-guaranteed numeric): `ctype` resolves
    /// the full class-aware type, `as_num` narrows it. Error wording matches the pre-Wave-4 paths
    /// (a checker-unreachable surface, kept faithful regardless).
    pub(in crate::compiler) fn num_ty(&self, e: &Expr) -> Result<NumTy, String> {
        let cty = self.ctype(e)?;
        Self::as_num(&cty).ok_or_else(|| match e {
            Expr::Ident(name, _) => format!("`{name}` is not numeric"),
            Expr::Call { callee, .. } => match &**callee {
                Expr::Ident(name, _) => format!("`{name}` does not return a numeric type"),
                _ => format!("cannot infer numeric type of {e:?}"),
            },
            _ => format!("cannot infer numeric type of {e:?}"),
        })
    }

    /// Resolve an expression's class-aware type (M2 Wave 4), mirroring `expr`'s resolution order so
    /// a field read / method result / nested member / class-typed payload each resolve once,
    /// recursively. Generalizes the old per-arm `num_ty`: an `Ident` resolves through a `match`-arm
    /// binding, then a local, then a bare field of `this`; `This` is the current class; `Member`
    /// walks the object's class to the field's type; a `Call` resolves to a function/constructor or
    /// method return type. Anything it can name but isn't numeric/class collapses to `Other`; only a
    /// genuinely unresolvable operand errors (the same surface that errored pre-Wave-4).
    pub(in crate::compiler) fn ctype(&self, e: &Expr) -> Result<CTy, String> {
        // S2.1-broad reified-operand side-table — a **FALLBACK**, not first: the normal class-aware
        // resolution wins whenever it yields a concrete type. Why: the map is keyed only by
        // `span.start`, and an injected prelude (parsed from its own 0-based source) can share a
        // `span.start` with a user expression — consulting it first hijacked a prelude `this.field`
        // read (the `datetimes.phg` regression). Reified applies ONLY when the normal path collapses
        // to `Other` (erased generics — `box.get() + 1`, a `List<T>`/`Map` return), exactly what the
        // table was built for. Empty on the run-family `compile` path ⇒ zero overhead.
        let normal = self.ctype_normal(e);
        if matches!(normal, Ok(ref c) if !matches!(c, CTy::Other)) {
            return normal;
        }
        if !self.reified_operands.is_empty() {
            let r = &self.reified_operands;
            let hit = match e {
                Expr::Call { span, .. } | Expr::Member { span, .. } | Expr::Index { span, .. } => {
                    r.get(&span.start).cloned()
                }
                Expr::Propagate { span, .. } => r.propagate(span.start),
                _ => None,
            };
            if let Some(cty) = hit {
                return Ok(cty);
            }
        }
        normal
    }

    /// The class-aware operand resolution proper; the reified-operand fallback in [`ctype`] wraps it.
    pub(in crate::compiler) fn ctype_normal(&self, e: &Expr) -> Result<CTy, String> {
        match e {
            Expr::Int(..) => Ok(CTy::Int),
            Expr::Float(..) => Ok(CTy::Float),
            Expr::Decimal { .. } => Ok(CTy::Decimal),
            // A string literal (incl. an interpolated one — both are `Expr::Str`) is `CTy::Str` so a
            // `"a" + s` concat lowers to `Op::Concat`; `bool`/`bytes` literals are non-operands.
            Expr::Str(..) => Ok(CTy::Str),
            Expr::Bool(..) | Expr::Bytes(..) => Ok(CTy::Other),
            // A list literal's element type is its elements' shared type (empty → `Other`), so an
            // index into it (`[1, 2, 3][0] + 1`) resolves as an operand (M3 S1.1). Every element votes,
            // as `match` arms do: two classes give `Other` (ARM-JOIN-NARROW: the first element alone
            // typed `[new Kid(1), new Par(2)][1]` as an exact `Kid`, and `with` rebuilt a `Par` as a
            // `Kid` on the VM).
            Expr::List(elems, _) => Ok(CTy::List(Box::new(
                match_bindings::join_arm_ctys(elems.iter().map(|el| self.ctype(el)))
                    .unwrap_or(CTy::Other),
            ))),
            // `xs[i]` resolves to the list's element type (so `xs[0] + 1` specializes); a non-list
            // receiver collapses to `Other` (checker-unreachable as an arithmetic operand).
            Expr::Index { object, index, .. } => {
                // A CONSTANT index into a list LITERAL reads that element's type directly, rather
                // than through the first-element approximation in the `Expr::List` arm above. Exact
                // for a real list (`[1, 2, 3][0]`), and it is the whole answer for a tuple literal
                // field read: an erased `(source: "x", bp: 3).bp` arrives here as
                // `List(["x", 3])[1]`, where the first-element rule resolves `Str` and `num_ty`
                // then rejects on the VM what the interpreter accepts.
                if let (Expr::List(elems, _), Expr::Int(i, _)) = (object.as_ref(), index.as_ref()) {
                    if let Some(el) = usize::try_from(*i).ok().and_then(|i| elems.get(i)) {
                        return self.ctype(el);
                    }
                }
                match self.ctype(object)? {
                    CTy::List(elem) => Ok(*elem),
                    CTy::Map(_, val) => Ok(*val), // `m[k]` resolves to the value type (M-RT S3)
                    // DEC-504 / Invariant 7: a tuple's positions have DIFFERENT types, so the index
                    // selects one rather than there being a single element type. The index is always a
                    // literal here — a named field read (`t.bp`) is rewritten to `t[<position>]` by
                    // `rewrite_tuple_fields`, and a computed index into a tuple is refused by the
                    // checker — so a non-literal falls through to `Other` and stays checker-unreachable.
                    CTy::Tuple(elems) => Ok(match index.as_ref() {
                        Expr::Int(i, _) => usize::try_from(*i)
                            .ok()
                            .and_then(|i| elems.get(i).cloned())
                            .unwrap_or(CTy::Other),
                        _ => CTy::Other,
                    }),
                    _ => Ok(CTy::Other),
                }
            }
            // A map literal's key/value types are its pairs' shared types (every pair votes, as list
            // elements do), so a `var m = ["a" => 1]; m["a"] + 1` specializes the arithmetic (M-RT S3).
            Expr::Map(pairs, _) => Ok(CTy::Map(
                Box::new(
                    match_bindings::join_arm_ctys(pairs.iter().map(|(k, _)| self.ctype(k)))
                        .unwrap_or(CTy::Other),
                ),
                Box::new(
                    match_bindings::join_arm_ctys(pairs.iter().map(|(_, v)| self.ctype(v)))
                        .unwrap_or(CTy::Other),
                ),
            )),
            Expr::Ident(name, _) => {
                if let Some(t) = self.binding_cty(name) {
                    Ok(t)
                } else if let Some(s) = self.resolve_local(name) {
                    let narrowed = self
                        .narrow_overlay
                        .borrow()
                        .iter()
                        .rev()
                        .find(|(slot, _)| *slot == s)
                        .map(|(_, c)| c.clone());
                    Ok(narrowed.unwrap_or_else(|| self.locals[s].ty.clone()))
                } else if let Some(t) = self.field_tags.get(name) {
                    Ok(t.clone())
                } else if let Some(meta) = self.fns.get(name) {
                    // A bare named-function reference in value position (e.g. `var f = dbl`) is a
                    // function value, so `f(x)` dispatches through `CallValue` like a lambda local.
                    Ok(CTy::Fn {
                        params: meta.params.clone(),
                        ret: Box::new(meta.ret.clone()),
                    })
                } else {
                    Err(format!("undefined variable `{name}`"))
                }
            }
            Expr::This(_) => match &self.cur_class {
                Some(c) => Ok(CTy::Class(c.clone())),
                None => Err("`this` used outside a method".into()),
            },
            Expr::Member { object, name, .. } => {
                // A `const` class constant resolves to its declared operand `CTy` (Feature A) — checked
                // first (before statics and `ctype(object)`, which would reject the bare class name).
                if let Some(cty) = self.const_cty(object, name) {
                    return Ok(cty);
                }
                // Static read `ClassName.field` resolves to the static's declared `CTy` (M-mut.7) —
                // checked first, since `ctype(object)` would reject the bare class name.
                if let Some(cty) = self.static_cty(object, name) {
                    return Ok(cty);
                }
                let obj_cty = self.ctype(object);
                // DEC-302: `s.value` on a backed enum resolves to its backing operand type (`Int`/
                // `Str`), so `from(9).value + 1` specializes — without this the VM rejects what the
                // interpreter accepts (the CTy-operand trap, Invariant 7).
                if name == "value" {
                    if let Ok(CTy::Class(n)) = &obj_cty {
                        if let Some(bt) = self.enum_backing_cty(n) {
                            return Ok(bt);
                        }
                    }
                }
                // A property hook read `o.name` (M-mut.7b): its operand type is the `<name>$get`
                // method's return type. Resolved before the field path so `o.fahrenheit + 1.0`
                // specializes — without it the VM would reject what the interpreter accepts (the
                // documented CTy-operand trap).
                if let Ok(CTy::Class(cls)) = &obj_cty {
                    if let Some(cty) = self.method_rets.get(&(cls.clone(), format!("{name}$get"))) {
                        return Ok(cty.clone());
                    }
                }
                match obj_cty? {
                    CTy::Class(cls) => self
                        .class_field_ctys
                        .get(&cls)
                        .and_then(|fs| fs.get(name))
                        .cloned()
                        .ok_or_else(|| crate::value::faults::no_field(name, &cls)),
                    _ => Err(format!("cannot infer type of field `{name}`")),
                }
            }
            Expr::Call { callee, args, .. } => match &**callee {
                Expr::Ident(name, _) => {
                    if let Some(meta) = self.fns.get(name) {
                        // An erased generic whose result echoes argument `i` (`id<T>(T x) -> T`):
                        // recover the operand type from that argument so `id(7) + 1` specializes on
                        // the VM exactly as the interpreter evaluates it (S2.1). Falls back to the
                        // (erased → `Other`) declared return for any other shape.
                        if let Some(i) = meta.generic_ret_from_param {
                            if let Some(arg) = args.get(i) {
                                return self.ctype(arg);
                            }
                        }
                        Ok(meta.ret.clone())
                    } else if self.classes.contains_key(name) {
                        Ok(CTy::Class(name.clone())) // a constructor returns its instance
                    } else if self.variants.contains_bare(name) {
                        Ok(CTy::Other) // an enum value: not numeric, not a class we track fields of
                    } else if let Some(slot) = self.resolve_local(name) {
                        // A function-value local (lambda): the call result is the lambda's ret type.
                        match &self.locals[slot].ty {
                            CTy::Fn { ret, .. } => Ok(*ret.clone()),
                            _ => Err(format!("cannot infer numeric type of {e:?}")),
                        }
                    } else {
                        Err(format!("cannot infer numeric type of {e:?}"))
                    }
                }
                // Native module-qualified call (`List.length(xs)`, …): resolve to the native's return
                // operand type, BEFORE `ctype(object)` (the qualifier is a bare module name — not a
                // value). Mirrors the emit-path guard (not a local/binding + `index_of_qualified`).
                // Without this, `List.length(xs) - 1` compiles on the interpreter but not the VM.
                Expr::Member {
                    object,
                    name,
                    safe: false,
                    ..
                } if matches!(&**object, Expr::Ident(q, _)
                    if self.resolve_local(q).is_none() && self.resolve_binding(q).is_none()
                        && crate::native::index_of_qualified(self.imports, q, name).is_some()) =>
                {
                    let Expr::Ident(q, _) = &**object else {
                        unreachable!("guard above already matched `object` as `Expr::Ident`")
                    };
                    Ok(native_ret_cty(
                        crate::native::index_of_qualified(self.imports, q, name)
                            .expect("guard above already resolved this qualified native"),
                    ))
                }
                // DEC-302 enum statics `Enum.from/tryFrom/cases`: the head is a bare enum name, so
                // resolve directly — `from`/`tryFrom` yield `CTy::Class(enum)`, `cases()` a
                // `List<enum>`. Without this `Enum.from(9).value + 1` is rejected (Invariant 7).
                Expr::Member {
                    object,
                    name,
                    safe: false,
                    ..
                } if matches!(&**object, Expr::Ident(en, _)
                    if self.resolve_local(en).is_none() && self.resolve_binding(en).is_none()
                        && self.enum_desc_range(en).is_some()
                        && matches!(name.as_str(), "cases" | "from" | "tryFrom")) =>
                {
                    let Expr::Ident(en, _) = &**object else {
                        unreachable!("guard above already matched `object` as `Expr::Ident`")
                    };
                    Ok(match name.as_str() {
                        "cases" => CTy::List(Box::new(CTy::Class(en.clone()))),
                        _ => CTy::Class(en.clone()), // from / tryFrom
                    })
                }
                // DEC-329.3 qualified variant construction `Enum.Variant(args)` — the canonical
                // post-`qualify_variants` form; same operand answer as the bare arm: an enum value.
                Expr::Member {
                    object,
                    name,
                    safe: false,
                    ..
                } if matches!(&**object, Expr::Ident(en, _)
                    if self.resolve_local(en).is_none() && self.resolve_binding(en).is_none()
                        && self.variants.get(Some(en), name).is_some()) =>
                {
                    Ok(CTy::Other)
                }
                // Static method call `ClassName.method(args)` (slice B0): the head is a bare class
                // name — resolve via `method_rets[(class, method)]`. Without this, `var f =
                // Router.compose(...)` collapses and a later `f(x)` is VM-rejected (parity break).
                Expr::Member {
                    object,
                    name,
                    safe: false,
                    ..
                } if matches!(&**object, Expr::Ident(cls, _)
                    if self.resolve_local(cls).is_none() && self.resolve_binding(cls).is_none()
                        && self.classes.contains_key(cls)) =>
                {
                    let Expr::Ident(cls, _) = &**object else {
                        unreachable!("guard above already matched `object` as `Expr::Ident`")
                    };
                    self.method_rets
                        .get(&(cls.clone(), name.clone()))
                        .cloned()
                        .ok_or_else(|| format!("no static method `{name}` on `{cls}`"))
                }
                // Method call: the return type is keyed on the receiver's runtime class.
                Expr::Member { object, name, .. } => match self.ctype(object)? {
                    CTy::Class(cls) => {
                        // S2.1 (methods): a generic method whose result echoes one of its own params
                        // (`pick<T>(T a, T b) -> T`) is erased to `Other` in `method_rets`; recover the
                        // operand type from the echoed argument so `u.pick(7, 8) + 1` specializes on the
                        // VM exactly as the interpreter evaluates it. Falls through to the (erased)
                        // declared return for any other shape.
                        if let Some(i) = self
                            .method_generic_ret_from_param
                            .get(&(cls.clone(), name.clone()))
                            .copied()
                        {
                            if let Some(arg) = args.get(i) {
                                return self.ctype(arg);
                            }
                        }
                        self.method_rets
                            .get(&(cls.clone(), name.clone()))
                            .cloned()
                            .ok_or_else(|| format!("no method `{name}` on `{cls}`"))
                    }
                    _ => Err(format!("cannot infer numeric type of {e:?}")),
                },
                _ => Err(format!("cannot infer numeric type of {e:?}")),
            },
            Expr::Unary { expr, .. } => self.ctype(expr),
            // `<=>` yields an `int` regardless of its operands, so it must NOT fall through to the
            // "result follows the LHS" rule below: `((1, 2) <=> (1, 3)) + 1` would otherwise resolve
            // its operand as `CTy::List` and the VM would reject what the interpreter accepts. This
            // is Invariant 7's MUST-CHECK, and the reason `<=>` needs an arm here while `< > <= >=`
            // do not (their `bool` result is never a legal arithmetic operand).
            Expr::Binary {
                op: crate::ast::BinaryOp::Spaceship,
                ..
            } => Ok(CTy::Int),
            // `a ?? b` with an untyped `a` (a literal `null`) takes a SCALAR `b`'s type, which the checker
            // makes `a`'s too (Invariant 7); never a class `b`, which may subclass `a`'s runtime class.
            Expr::Binary {
                op: crate::ast::BinaryOp::Coalesce,
                lhs,
                rhs,
                ..
            } => match self.ctype(lhs) {
                Ok(CTy::Other) => match self.ctype(rhs) {
                    Ok(t @ (CTy::Int | CTy::Float | CTy::Decimal | CTy::Str)) => Ok(t),
                    _ => Ok(CTy::Other),
                },
                lhs => lhs,
            },
            Expr::Binary { lhs, .. } => self.ctype(lhs),
            // `value instanceof C` is a `bool` — never an arithmetic operand, but a `var b = …`
            // initializer reads `ctype`, so resolve it to `Other` rather than erroring.
            Expr::InstanceOf { .. } => Ok(CTy::Other),
            // A primitive `as` CONVERSION is rewritten to a native call before this backend, so the
            // only primitive `Cast` reaching here is the IDENTITY (`T as T`, `core.rs` compiles the
            // value unchanged) — its type is its operand's. Without this arm `(x as float) / 2.0`
            // with `x` already a float was a VM compile error the checker had passed (Invariant 7).
            // A class `as` is the checked DOWNCAST, whose result is `T?` — never a numeric operand.
            Expr::Cast {
                value, type_name, ..
            } => match type_name.as_str() {
                "int" | "float" | "string" | "bool" | "decimal" => self.ctype(value),
                _ => Ok(CTy::Other),
            },
            // `inner!` unwraps `T?` to `T`; its operand type is the inner's (so `o! + 1` specializes
            // — `resolve_cty(Optional)` already yields the inner `CTy`). M3 S2.5.
            Expr::Force { inner, .. } => self.ctype(inner),
            // `expr?` unwraps a `Result<T, E>` to its `Success` payload, erased here; the `ctype`
            // fallback above supplies the checker's type (TRY-UNWRAP-OPERAND).
            Expr::Propagate { .. } => Ok(CTy::Other),
            // `obj with { … }` yields a fresh instance of `obj`'s class — same compile-type as `obj`.
            Expr::CloneWith { object, .. } => self.ctype(object),
            // A `match` value's type is its arms' shared type (checker-guaranteed), each arm typed under
            // its own bindings, so `var x = match … { … }` specializes like an explicit local (R9-K1).
            // A throwing arm (DEC-532) contributes no type; incompatible arms give `Other`.
            Expr::Match {
                scrutinee, arms, ..
            } => self.ctype_match(scrutinee, arms),
            // A range materializes to `List<int>`, so its compile-type is `List(Int)` — carrying the
            // element type lets `(0..n)[i] + 1` (or a range bound to a `var`, then indexed) specialize.
            Expr::Range { .. } => Ok(CTy::List(Box::new(CTy::Int))),
            // Both `if` branches vote (`match_bindings::join_arm_ctys`, like `Match`), so `var x = if (c)
            // { 1 } else { 2 }` specializes on `x`, two classes give `Other`; a throwing branch defers.
            // DEC-535: when the condition narrows a local, each arm is typed under ITS narrowing, and
            // the arms must AGREE — the checker types the expression as the wider arm, so a
            // disagreement is `Other`, never one arm's guess.
            Expr::If {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.prim_narrowings(cond, true).is_empty()
                    && self.prim_narrowings(cond, false).is_empty()
                {
                    // IF-CLASS-ARM-TYPE: both branches vote, as `match` arms do (R9-K1).
                    let branches: [&Expr; 2] = [then_expr, else_expr];
                    return match_bindings::join_arm_ctys(
                        branches
                            .iter()
                            .filter(|b| !matches!(**b, Expr::Throw { .. }))
                            .map(|b| self.ctype(b)),
                    );
                }
                let e = self.ctype_narrowed(else_expr, cond, false);
                if let Expr::Throw { .. } = **then_expr {
                    return e;
                }
                let t = self.ctype_narrowed(then_expr, cond, true);
                match (t, e) {
                    (Ok(t), _) if matches!(**else_expr, Expr::Throw { .. }) => Ok(t),
                    (Ok(t), Ok(e)) if t == e => Ok(t),
                    _ => Ok(CTy::Other),
                }
            }
            // `throw e` never produces a value; only reached when every arm throws.
            Expr::Throw { .. } => Ok(CTy::Other),
            // A lambda's compile-time type reflects its declared params and return type so that
            // a `var f = function(int x) => x + 1` local later resolves calls on `f` to `CallValue`.
            Expr::Lambda { params, ret, .. } => Ok(CTy::Fn {
                params: params.iter().map(|p| resolve_cty(&p.ty)).collect(),
                ret: Box::new(ret.as_ref().map_or(CTy::Other, resolve_cty)),
            }),
            // A `parent.m(…)` / `parent(A).m(…)` result resolves to the target method's return type
            // (M-RT super/parent) — keyed on the resolved declaring class — so a parent call used as an
            // arithmetic operand (`parent.combine(…) + 1`) specializes on the VM, matching the
            // interpreter (the documented CTy-operand parity trap).
            Expr::ParentCall {
                ancestor, method, ..
            } => Ok(self.parent_ret_cty(ancestor.as_deref(), method)),
            // `spawn <call>` is a `Task<T>` handle (M6 W4). Modeled as `CTy::Class("Task")` (the
            // reserved built-in) so `var t = spawn f(); t.join()` dispatches the `Op::Join` lowering —
            // without it the instance-method path would not recognize the receiver. (The payload type
            // `T` is not carried, so a `t.join()`/`ch.receive()` result is not specialized to `AddI`/etc.
            // when used directly as an arithmetic operand — it still runs correctly via the polymorphic
            // arithmetic path, only without the int/float fast op; byte-identity is unaffected.)
            Expr::Spawn { .. } => Ok(CTy::Class("Task".to_string())),
            // A coalesce's `null` LHS (see the `Coalesce` arm); the catch-all used to error here.
            Expr::Null(_) | Expr::NewColl { .. } => Ok(CTy::Other),
            // Expanded or rejected before the compiler (each is `unreachable!` in `expr/core.rs`).
            // Named rather than caught, so a new variant has to choose its arm here.
            Expr::Html(..)
            | Expr::TaggedTemplate { .. }
            | Expr::Inject { .. }
            | Expr::OverloadSelect { .. }
            | Expr::Pipe { .. }
            | Expr::PipePlaceholder(_)
            | Expr::NamedArg { .. }
            | Expr::New(..)
            | Expr::Tuple(..) => Err(format!("cannot infer numeric type of {e:?}")),
        }
    }

    /// Numeric refinement of a `CTy` — the bridge from "what type the operand is" to "which
    /// specialized arithmetic op." `None` for non-numeric types (a defensive path: the checker
    /// already guarantees arithmetic operands are numeric).
    pub(in crate::compiler) fn as_num(ty: &CTy) -> Option<NumTy> {
        match ty {
            CTy::Int => Some(NumTy::Int),
            CTy::Float => Some(NumTy::Float),
            CTy::Decimal => Some(NumTy::Decimal),
            // A tuple is no more a numeric operand than a list is (DEC-504). It is listed
            // explicitly rather than swept into a `_`: this match is what turns "the operand's
            // type" into "which specialized arithmetic op", so a new `CTy` absorbed silently here
            // is precisely the Invariant-7 trap. Arithmetic reaches a tuple only through a
            // POSITION (`t.bp + 1` -> `t[1] + 1`), which resolves to that position's own `CTy`.
            CTy::Str
            | CTy::Class(_)
            | CTy::Other
            | CTy::List(_)
            | CTy::Tuple(_)
            | CTy::Map(..)
            | CTy::Fn { .. } => None,
        }
    }
}
