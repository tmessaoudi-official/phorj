//! PHP transpiler — call (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;

/// The Invariant-14 tier-2 refusal code for `Http.serve` (DEC-331 D5/D7), as a NAMED CONST rather
/// than inline in the message.
///
/// This is not tidiness. Both coverage ratchets — `cli::tests::explain_ratchet` and
/// `scripts/surface-ratchet.sh` — recognize a diagnostic code only as a STANDALONE quoted string or
/// a bracketed `[E-…]`. A code buried at the head of a longer sentence is invisible to both, which is
/// how `E-CONCURRENCY-NO-PHP` (spelled exactly that way in `transpile/expr.rs`) reached this many
/// releases without either ratchet knowing it exists. Naming it makes the `phg explain` entry
/// MECHANICALLY required instead of merely intended.
const E_TRANSPILE_SERVE: &str = "E-TRANSPILE-SERVE";

impl Transpiler {
    pub(super) fn emit_call(&mut self, callee: &Expr, args: &[Expr]) -> Result<String, String> {
        // INVARIANT 14, TIER 2 (DEC-331 D5/D7) — `Http.serve` has no faithful idiomatic PHP mapping:
        // PHP is *served by* a web server rather than being one, so any emission would be a silent
        // semantic downgrade, which the ladder forbids outright. Refuse loudly instead, exactly as
        // `Expr::Spawn` does for green threads (`E-CONCURRENCY-NO-PHP`, `transpile/expr.rs`).
        //
        // KEYED ON THE CALL, deliberately — not on the `Core.Http` import and not on the `Web` entry
        // kind. The injected `class Http` is present in EVERY `import Core.Http;` program, and
        // `#[Entry(kind: EntryKind.Web)]` programs transpile clean today (verified at the time on
        // `examples/web/core-http.phg`, since converted to the `examples/web/core-http/` project by
        // S3.3d, plus `handler.phg`), so either cheaper key would refuse the five
        // shipped `examples/web/*` and break Invariant 1's example corpus. The `serve` here is the
        // injected prelude's static method; the prelude DEFINES it but never CALLS it, so this arm
        // cannot fire on the injected source itself.
        if let Expr::Member { object, name, .. } = callee {
            if name == "serve" && matches!(object.as_ref(), Expr::Ident(o, _) if o == "Http") {
                return Err(format!(
                    "{E_TRANSPILE_SERVE}: `Http.serve` cannot be transpiled to PHP — PHP is served \
                     BY a web server rather than being one, and no faithful idiomatic mapping \
                     exists (THE LADDER RULE, Invariant 14 tier 2). Run this program with \
                     `phg serve`."
                ));
            }
        }
        if let Expr::Ident(name, _) = callee {
            // Fault intrinsics (M-faults 2a) → PHP exceptions (a `throw` expression, PHP 8.0+). The
            // fault text is single-sourced on `FaultMsg::message` so it reads identically to the
            // backends (panics aren't runnable examples, so this isn't oracle-compared, but it stays
            // valid, faithful PHP).
            use crate::chunk::FaultMsg;
            match name.as_str() {
                "panic" => {
                    let m = FaultMsg::Panic(lit_arg(args.first())).message();
                    return Ok(format!("throw new \\Error(\"{}\")", php_escape(&m)));
                }
                "todo" => {
                    return Ok(format!(
                        "throw new \\Error(\"{}\")",
                        php_escape(&FaultMsg::Todo.message())
                    ));
                }
                "unreachable" => {
                    return Ok(format!(
                        "throw new \\Error(\"{}\")",
                        php_escape(&FaultMsg::Unreachable.message())
                    ));
                }
                "assert" => {
                    let c = self.emit_expr(&args[0])?;
                    let m = FaultMsg::Assert(lit_arg(args.get(1))).message();
                    return Ok(format!(
                        "({c} ? null : throw new \\Error(\"{}\"))",
                        php_escape(&m)
                    ));
                }
                _ => {}
            }
            if name == crate::checker::KEY_HELPER {
                return self.emit_key_call(args);
            }
            if name == crate::checker::ORDERED_HELPER {
                return self.emit_ordered_call(args);
            }
            let (binds, argv) = self.emit_call_args(args)?;
            if let Some(f) = self.keyed_free(name) {
                return Ok(native_order::wrap(&binds, format!("{f}({argv})")));
            }
            // Enum variant or class construction → `new`; mirrors the evaluator's dispatch. A
            // cross-package class name is mangled (FQN); a variant subclass lives in its enum's
            // namespace, so a cross-package variant is constructed fully-qualified too.
            // A class before a variant (VARIANT-SHADOWS-CLASS): every variant the checker resolves
            // arrives qualified (`qualify_variants`), so a bare name that is also a class is the class.
            if self.classes.contains(name) && !self.foreign_classes.contains(name) {
                return Ok(native_order::wrap(
                    &binds,
                    format!("new {}({argv})", php_type_ref(name)),
                ));
            }
            if let Some(en) = self.variant_owner.get(name).cloned() {
                return Ok(native_order::wrap(
                    &binds,
                    format!("new {}({argv})", self.variant_ref(&en, name)),
                ));
            }
            // M8.5: construct a foreign PHP class as `new \Name(…)` (global).
            if self.foreign_classes.contains(name) {
                return Ok(native_order::wrap(&binds, format!("new \\{name}({argv})")));
            }
            if self.classes.contains(name) {
                return Ok(native_order::wrap(
                    &binds,
                    format!("new {}({argv})", php_type_ref(name)),
                ));
            }
            // A closure stored in a local variable (e.g. a `\Closure` parameter or a `var`-bound
            // lambda) must be called as `$f(…)` — PHP requires the `$` sigil on variable-call sites.
            if self.is_local(name) {
                return Ok(native_order::wrap(&binds, format!("${name}({argv})")));
            }
            // M8.5: a foreign `declare function` call → the global PHP form `\name(…)`, so it resolves
            // to the PHP builtin/library function even inside a namespace block.
            if self.foreign_fns.contains(name) {
                return Ok(native_order::wrap(&binds, format!("\\{name}({argv})")));
            }
            // A resolved cross-package call carries a mangled (`\`-bearing) name → emit it
            // fully-qualified (leading `\`). A bare name (same-`Main`-namespace call) stays bare.
            // DEC-420: mangled iff the leaf collides with a PHP builtin — same helper as the definition.
            if self.namespaced && name.contains('\\') {
                return Ok(native_order::wrap(
                    &binds,
                    format!("\\{}({argv})", php_free_fn_name(name)),
                ));
            }
            return Ok(native_order::wrap(
                &binds,
                format!("{}({argv})", php_free_fn_name(name)),
            )); // free function
        }
        if let Expr::Member { .. } = callee {
            return self.emit_member_call(callee, args);
        }
        // A lambda literal OR any general expression that evaluates to a function value — `adder()(x)`
        // (call a returned closure), `fns[i](x)`, `(c ? f : g)(x)`. PHP invokes a callable value with
        // `(<expr>)(args)`. The checker has verified the callee is function-typed; mirrors the VM's
        // `CallValue` path and the interpreter, so all three backends agree.
        let f = self.emit_expr(callee)?;
        let (binds, argv) = self.emit_call_args(args)?;
        let call = format!("({f})({argv})");
        Ok(native_order::wrap(&binds, call))
    }

    pub(super) fn emit_args(&mut self, args: &[Expr]) -> Result<String, String> {
        let parts: Result<Vec<_>, _> = args.iter().map(|a| self.emit_expr(a)).collect();
        Ok(parts?.join(", "))
    }

    /// A call's arguments, and the bindings its call text must be wrapped in (`native_order::wrap`).
    /// A list in WRITTEN order (DEC-643, `ast::arg_slots`) binds each argument that can have an effect
    /// to a temporary in that order, then passes the values by slot; a positional list binds nothing.
    pub(super) fn emit_call_args(
        &mut self,
        args: &[Expr],
    ) -> Result<(Vec<String>, String), String> {
        if crate::ast::arg_slots(args).is_none() {
            return Ok((Vec::new(), self.emit_args(args)?));
        }
        let vals: Vec<&Expr> = args.iter().map(crate::ast::arg_value).collect();
        let argv: Result<Vec<_>, _> = vals.iter().map(|a| self.emit_expr(a)).collect();
        let ordered: Vec<bool> = vals.iter().map(|a| native_order::ordered(a)).collect();
        let (binds, argv) = native_order::bind(&argv?, &ordered, &mut self.tmp);
        Ok((binds, crate::ast::into_slot_order(args, argv).join(", ")))
    }

    pub(super) fn emit_member_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
    ) -> Result<String, String> {
        if let Expr::Member {
            object, name, safe, ..
        } = callee
        {
            // DEC-329.3: qualified enum-variant construction `Enum.Variant(args)` — the canonical
            // form `qualify_variants` produces for EVERY construction. Emits the same variant
            // class the bare path does. The guard (declared enum head + declared variant, never a
            // local) cannot capture a native/static call: variants are PascalCase and module
            // functions camelCase (naming SSOT), and `cases`/`from`/`tryFrom` are checker-reserved.
            if !*safe {
                if let Expr::Ident(en, _) = &**object {
                    if !self.is_local(en) && self.enums.contains(en) && self.variants.contains(name)
                    {
                        let (binds, argv) = self.emit_call_args(args)?;
                        let call = format!("new {}({argv})", self.variant_ref(en, name));
                        return Ok(native_order::wrap(&binds, call));
                    }
                }
            }
            // Namespaced native call: `console.println(x)` → the native's PHP erasure (M3 Wave 1).
            // Resolved through the import map (the transpiler has no variable scope to tell a
            // qualifier from a value; the checker rejects a local shadowing an imported qualifier,
            // so a same-spelled value receiver is impossible).
            if !*safe {
                if let Expr::Ident(q, _) = &**object {
                    // Resolve the native: normally via the import map (no scope to tell a qualifier
                    // from a value). A primitive `as`-cast rewrite (M4 as-matrix) synthesizes an
                    // *un-imported* `Convert.*`/`Text.*` call; resolve those two leaves directly. Safe
                    // because (a) the checker rejects any user-written un-imported stdlib call
                    // (E-UNKNOWN-IDENT), and (b) we skip the fallback when `q` is a user class — so a
                    // user `Convert`/`Text` static call still wins.
                    let cast_leaf = matches!(q.as_str(), "Conversion" | "String" | "Decimal")
                        && !self.classes.contains(q);
                    let resolved = self
                        .imports
                        .get(q)
                        .and_then(|m| crate::native::index_of(m, name))
                        .or_else(|| {
                            cast_leaf
                                .then(|| crate::native::index_of_by_leaf(q, name))
                                .flatten()
                        });
                    if let Some(idx) = resolved {
                        let argv: Vec<String> = args
                            .iter()
                            .map(|a| self.emit_expr(a))
                            .collect::<Result<_, _>>()?;
                        // The gated `__phorj_*` helper flags this native needs (`native_gates.rs`).
                        let nat = &crate::native::registry()[idx];
                        self.mark_native_gates(nat);
                        // DEC-643: each argument once, left to right — bound to temps first when
                        // the emitter places one out of order, twice, never, or lazily.
                        let ordered: Vec<bool> = args.iter().map(native_order::ordered).collect();
                        let probe: Vec<String> =
                            (0..argv.len()).map(native_order::probe_arg).collect();
                        let shape = self.native_php(nat, args, &probe);
                        let (binds, argv) = if native_order::needs_binding(
                            &native_order::arg_uses(&shape),
                            &ordered,
                        ) {
                            native_order::bind(&argv, &ordered, &mut self.tmp)
                        } else {
                            (Vec::new(), argv)
                        };
                        let php = self.native_php(nat, args, &argv);
                        // DEC-256 per-function ladder: a native-only String function (Unicode
                        // case/graphemes — PHP needs forbidden ini extensions) hard-errors when
                        // actually CALLED; the module import alone stays transpilable.
                        if php.contains("__PHORJ_NATIVE_ONLY_UNICODE__") {
                            return Err(format!(
                                "E-TRANSPILE-UNICODE: `String.{}` is native-only — Unicode case/grapheme functions need PHP's mbstring/intl ini extensions, which the transpile rules forbid (THE LADDER RULE). Run this program with `phg run`; the codepoint tier (`String.codepointLength`/`codepoints`) transpiles.",
                                nat.name
                            ));
                        }
                        // Inside a namespace block a bare `strlen(...)` would resolve to
                        // `CurrentNs\strlen`; emit `\strlen(...)` for global-function natives (M5-8).
                        let php = if self.namespaced && looks_like_global_call(&php) {
                            format!("\\{php}")
                        } else {
                            php
                        };
                        // An operator-shaped erasure is ONE operand to whatever encloses it (row 4h0).
                        let php = one_operand(php, matches!(nat.ret, crate::types::Ty::Void));
                        // DEC-255: these natives return an int their PHP builtin SILENTLY promotes to
                        // float on overflow (`Math.abs` at `i64::MIN`, `List.sum`/`List.product`), where
                        // phorj faults (`Math.integerPower` erases to `__phorj_checked_pow`, R9-AE-1).
                        // Wrap the (already namespace-resolved) builtin in `__phorj_checked_int`, which
                        // throws on the promotion (`is_float`), so the PHP leg faults in lockstep.
                        let php = if matches!(
                            (nat.module, nat.name),
                            ("Core.Math", "abs") | ("Core.List", "sum") | ("Core.List", "product") // DEC-560
                        ) {
                            self.gates.uses_checked_int = true;
                            let bs = if self.namespaced { "\\" } else { "" };
                            format!("{bs}__phorj_checked_int({php})")
                        } else {
                            php
                        };
                        return Ok(native_order::wrap(&binds, php));
                    }
                }
            }
            // DEC-302 enum static methods `Enum.cases()`/`from(x)`/`tryFrom(x)` → PHP
            // `Enum::method(args)` (representation B — the methods are emitted on the base class by
            // `emit_enum`). `php_type_ref` gives the same base-class reference `emit_enum` declared.
            if !*safe {
                if let Expr::Ident(en, _) = &**object {
                    if !self.is_local(en)
                        && self.enums.contains(en)
                        && matches!(name.as_str(), "cases" | "from" | "tryFrom")
                    {
                        let a = self.emit_args(args)?;
                        return Ok(format!("{}::{name}({a})", php_type_ref(en)));
                    }
                }
            }
            // Static method call `ClassName.method(args)` (slice B0) → PHP `Class::method(args)`.
            // The head is a class name (not a local), resolved after the native path (matching the
            // other backends' ordering); `php_type_ref` gives the same reference `new` uses (FQN in
            // namespaced mode).
            if !*safe {
                if let Expr::Ident(cls, _) = &**object {
                    // M8.5: a static call on a foreign class → `\Name::method(…)` (global).
                    if !self.is_local(cls) && self.foreign_classes.contains(cls) {
                        let (binds, a) = self.emit_call_args(args)?;
                        return Ok(native_order::wrap(&binds, format!("\\{cls}::{name}({a})")));
                    }
                    if !self.is_local(cls) && self.classes.contains(cls) {
                        let (binds, a) = self.emit_call_args(args)?;
                        let member = self.keyed_member(std::slice::from_ref(cls), name);
                        let call = format!("{}::{member}({a})", php_type_ref(cls));
                        return Ok(native_order::wrap(&binds, call));
                    }
                }
            }
            let o = self.emit_receiver(object)?;
            let (mut binds, a) = self.emit_call_args(args)?;
            // DEC-643: a receiver that can have an effect still runs before the bound arguments.
            let o = if !binds.is_empty() && native_order::ordered(object) {
                self.tmp += 1;
                let t = format!("$__phorj_a{}", self.tmp);
                binds.insert(0, format!("{t} = ({o})"));
                t
            } else {
                o
            };
            let callee = self.keyed_value_call(&o, name, *safe);
            let call = format!("{callee}({a})");
            // The null test of an interface-typed `?.` is a conditional: one operand to what encloses it.
            let call = if callee.starts_with('(') && callee.contains(" === null ? ") {
                format!("({call})")
            } else {
                call
            };
            return Ok(native_order::wrap(&binds, call));
        }
        Err("transpile error: bad member call".into())
    }
}
