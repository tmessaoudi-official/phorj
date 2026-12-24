//! The `CTy` of a call's result, split from `cty.rs` (Invariant 13): a free function, a
//! constructor, an enum value, a lambda local, a qualified native, an enum static, a qualified
//! variant, a static method and an instance method. ⚠ Invariant 7: a call form whose result can be
//! an arithmetic operand needs an arm here.

use super::*;

impl Compiler<'_> {
    /// [`Self::ctype`] of `Expr::Call { callee, args, .. }`; `e` is the whole call (error text).
    pub(in crate::compiler) fn ctype_call(
        &self,
        e: &Expr,
        callee: &Expr,
        args: &[Expr],
    ) -> Result<CTy, String> {
        match callee {
            Expr::Ident(name, _) => {
                if let Some(meta) = self.called_fn(name) {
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
            Expr::Member {
                object, name, safe, ..
            } => match self.ctype(object)? {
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
                // `x?.m(..)` on an untyped receiver: untyped, as for a safe field read above.
                CTy::Other if *safe => Ok(CTy::Other),
                _ => Err(format!("cannot infer numeric type of {e:?}")),
            },
            _ => Err(format!("cannot infer numeric type of {e:?}")),
        }
    }
}
