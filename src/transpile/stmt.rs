//! PHP transpiler — stmt (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;

impl Transpiler {
    pub(super) fn emit_stmt(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            // DEC-364 `using` — emit THE shared lowering (`ast::lower_using`), so the PHP leg is a
            // literal `try`/`finally` over the same tree the two Rust legs run. No `__phorj_*`
            // helper is needed (Invariant 16's byte-identity trade does not arise here).
            Stmt::Using {
                ty,
                name,
                init,
                body,
                span,
            } => {
                self.emit_stmt(&crate::ast::lower_using(ty, name, init, body, *span))?;
            }
            // `match` is handled at statement granularity (return / var-decl-init position).
            // These specific arms must precede the generic VarDecl/Return arms.
            Stmt::Return {
                value: Some(Expr::Match {
                    scrutinee, arms, ..
                }),
                ..
            } => {
                self.emit_match(scrutinee, arms, MatchTarget::Return)?;
            }
            Stmt::VarDecl {
                ty,
                name,
                init: Expr::Match {
                    scrutinee, arms, ..
                },
                ..
            } => {
                self.declare(name);
                self.emit_match(scrutinee, arms, MatchTarget::Assign(name.clone()))?;
                // UNTYPED-CHECKED-OPERAND: like the generic arm, keep the local's operand kind (an
                // untyped `int mv = match …` made `mv * 4` skip `__phorj_checked_mul`).
                let kind = match kind_of_type(ty) {
                    OpKind::Other => self.branches_kind_of_arms(scrutinee, arms),
                    k => k,
                };
                self.declare_kind(name, kind);
            }
            // `T x = expr?;` (M-faults 2a) — PHP cannot caller-return from an expression, so the `?` is
            // hoisted to statements here: stash the Result in `$x`, return it unchanged if it is `Failure`,
            // else unwrap the `Success` payload in place. The checker restricts `?` to this position, so the
            // expression-level `Expr::Propagate` arm in `emit_expr` is unreachable.
            Stmt::VarDecl {
                ty,
                name,
                init: Expr::Propagate { inner, .. },
                ..
            } => {
                let v = self.emit_expr(inner)?;
                self.declare(name);
                // The declared type only, never `Result`'s arguments (`?` is duck-typed, DEC-329.3).
                // A `var` int/decimal payload arrives here already annotated by the checker
                // (`record_inferred_var`, UNTYPED-DECIMAL-OPERAND); any other `var` stays untyped.
                self.declare_kind(name, kind_of_type(ty));
                // DEC-329.3: `?` is DUCK-TYPED (any Result-shaped enum), and variant classes are
                // enum-scoped — so the `Failure` test covers EVERY enum declaring one (sorted for
                // determinism; a single owner — the common case — is a single `instanceof`).
                let mut fail_owners: Vec<&String> = self
                    .variant_fields
                    .keys()
                    .filter(|(_, v)| v == "Failure")
                    .map(|(e, _)| e)
                    .collect();
                fail_owners.sort();
                let err = fail_owners
                    .iter()
                    .map(|en| format!("${name} instanceof {}", self.variant_ref(en, "Failure")))
                    .collect::<Vec<_>>()
                    .join(" || ");
                self.line(&format!("${name} = {v};"));
                self.line(&format!("if ({err}) {{ return ${name}; }}"));
                // The `Success` unwrap is POSITIONAL (payload[0] — exactly the interpreter's
                // `e.payload[0]` / the VM's `GetEnumField(0)`): with one Success-owning enum the
                // named first field is emitted (pretty); with several (whose field names may
                // differ) the positional first-property read is the faithful general form.
                let mut ok_owners: Vec<&String> = self
                    .variant_fields
                    .keys()
                    .filter(|(_, v)| v == "Success")
                    .map(|(e, _)| e)
                    .collect();
                ok_owners.sort();
                match ok_owners.as_slice() {
                    [only] => {
                        let ok_field = self
                            .variant_fields
                            .get(&((*only).clone(), "Success".to_string()))
                            .and_then(|f| f.first())
                            .cloned()
                            .unwrap_or_else(|| "value".to_string());
                        self.line(&format!("${name} = ${name}->{ok_field};"));
                    }
                    _ => self.line(&format!(
                        "${name} = array_values(get_object_vars(${name}))[0];"
                    )),
                }
            }
            Stmt::VarDecl { ty, name, init, .. } => {
                let e = self.emit_expr(init)?;
                self.declare(name);
                // T6: record the local's operand kind — prefer the explicit annotation; for `var`
                // (`Type::Infer`) fall back to the initializer's resolved kind.
                let kind = match kind_of_type(ty) {
                    OpKind::Other => self.expr_kind(init),
                    k => k,
                };
                self.declare_kind(name, kind);
                self.line(&format!("${name} = {e};"));
            }
            Stmt::Assign { target, value, .. } => {
                // Reassignment (`$x = …;`) and value-type element set (`$xs[$i] = …;`, M-mut.5) share
                // one shape: the lhs is the target rendered as an expression. PHP arrays are COW value
                // types, so `$xs[$i] = $e` has the same value semantics as Phorj's `Op::SetIndex`.
                // `mutable`/immutable is erased (PHP locals are always mutable).
                let lhs = match target {
                    Expr::Ident(n, _) => format!("${n}"),
                    // Element set `$xs[$i]` (M-mut.5) and instance-field set `$o->f` (M-mut.6) both
                    // render the target as a PHP lvalue expression. PHP objects are mutable handles,
                    // so `$o->f = $e` is byte-identical to the backends' `Op::SetField`. DEC-255:
                    // `emit_lvalue` keeps an index target BARE (`$xs[$i]`) — the read path's
                    // `__phorj_index(...)` wrapper is not a valid assignment target.
                    Expr::Index { .. } | Expr::Member { .. } => self.emit_lvalue(target)?,
                    _ => unreachable!("checker rejects other assignment targets"),
                };
                let e = self.emit_expr(value)?;
                self.line(&format!("{lhs} = {e};"));
            }
            Stmt::Return { value, .. } => match value {
                Some(e) => {
                    let s = self.emit_expr(e)?;
                    self.line(&format!("return {s};"));
                }
                None => self.line("return;"),
            },
            Stmt::If {
                cond,
                bind,
                guard,
                then_block,
                else_block,
                ..
            } => {
                let c = self.emit_expr(cond)?;
                self.push_scope();
                if let Some(name) = bind {
                    self.declare(name);
                    // UNTYPED-CHECKED-OPERAND: `if (var x = opt)` binds the non-null payload.
                    self.declare_kind(name, self.operand_kind(cond));
                }
                // `if (var x = opt)` → PHP `if (($x = <scrutinee>) !== null)`: the assignment-in-
                // condition binds `$x` and the `!== null` test mirrors the optional narrowing. A
                // `when g` guard is a second conjunct, `&& (g)`, emitted after `$x` is declared so it
                // reads the binding; `&&` evaluates it only once the bind succeeded.
                match (bind, guard) {
                    (Some(name), Some(g)) => {
                        let g = self.emit_expr(g)?;
                        self.line(&format!("if ((${name} = {c}) !== null && ({g})) {{"));
                    }
                    (Some(name), None) => self.line(&format!("if ((${name} = {c}) !== null) {{")),
                    (None, _) => self.line(&format!("if ({c}) {{")),
                }
                self.indent += 1;
                for st in then_block {
                    self.emit_stmt(st)?;
                }
                self.pop_scope();
                self.indent -= 1;
                if let Some(eb) = else_block {
                    self.line("} else {");
                    self.indent += 1;
                    self.push_scope();
                    for st in eb {
                        self.emit_stmt(st)?;
                    }
                    self.pop_scope();
                    self.indent -= 1;
                }
                self.line("}");
            }
            Stmt::For {
                ty,
                name,
                val,
                iter,
                body,
                ..
            } => {
                let it = self.emit_expr(iter)?;
                self.push_scope();
                if let Some((vty, vname)) = val {
                    // B1 two-binding Map form → PHP `foreach ($map as $k => $v)`.
                    self.line(&format!("foreach ({it} as ${name} => ${vname}) {{"));
                    self.indent += 1;
                    // R9-AE-7: PHP stores an integer-like string key as an int; give it back as
                    // the `string` the binding is typed with.
                    if matches!(kind_of_type(ty), OpKind::Str) {
                        self.line(&format!("${name} = (string) ${name};"));
                    }
                    self.declare(name);
                    self.declare_kind(name, kind_of_type(ty));
                    self.declare(vname);
                    self.declare_kind(vname, kind_of_type(vty));
                } else {
                    // A `string` iterates its codepoints, as the backends' `char` walk does. PHP
                    // `foreach` over a raw string is invalid, so the string goes through an inline
                    // generator that reads one UTF-8 sequence at a time from the bytes: `str_split`
                    // walked bytes, and any split holds the whole text in an array. Its own closure
                    // scope keeps its locals apart from the loop body's. A List/Set transpiles to a
                    // PHP array `foreach` directly.
                    let src = if matches!(self.operand_kind(iter), OpKind::Str) {
                        format!(
                            "(static function ($s) {{ $n = strlen($s); for ($i = 0; $i < $n; $i += $l) {{ \
                             $o = ord($s[$i]); $l = $o < 0x80 ? 1 : ($o < 0xE0 ? 2 : ($o < 0xF0 ? 3 : 4)); \
                             yield substr($s, $i, $l); }} }})({it})"
                        )
                    } else {
                        it
                    };
                    self.line(&format!("foreach ({src} as ${name}) {{"));
                    self.indent += 1;
                    self.declare(name);
                    // T6: the loop variable's element type drives operand specialization in the body
                    // (`for (int i in 0..n) { … i / 2 … }` → native `intdiv`).
                    self.declare_kind(name, kind_of_type(ty));
                }
                for st in body {
                    self.emit_stmt(st)?;
                }
                self.pop_scope();
                self.indent -= 1;
                self.line("}");
            }
            Stmt::While {
                cond,
                body,
                post_cond,
                ..
            } => {
                if *post_cond {
                    self.line("do {");
                    self.indent += 1;
                    self.push_scope();
                    for st in body {
                        self.emit_stmt(st)?;
                    }
                    self.pop_scope();
                    self.indent -= 1;
                    let c = self.emit_expr(cond)?;
                    self.line(&format!("}} while ({c});"));
                } else {
                    let c = self.emit_expr(cond)?;
                    self.line(&format!("while ({c}) {{"));
                    self.indent += 1;
                    self.push_scope();
                    for st in body {
                        self.emit_stmt(st)?;
                    }
                    self.pop_scope();
                    self.indent -= 1;
                    self.line("}");
                }
            }
            Stmt::CFor {
                init,
                cond,
                step,
                body,
                ..
            } => {
                // A real PHP `for (init; cond; step)` — NOT lowered to a `while`, because PHP's
                // `continue` inside a `for` runs the `step` (a `while` would skip it).
                self.push_scope(); // init's binding
                let init_s = match init {
                    Some(s) => self.emit_for_clause(s)?,
                    None => String::new(),
                };
                let cond_s = match cond {
                    Some(c) => self.emit_expr(c)?,
                    None => String::new(),
                };
                let step_s = match step {
                    Some(s) => self.emit_for_clause(s)?,
                    None => String::new(),
                };
                self.line(&format!("for ({init_s}; {cond_s}; {step_s}) {{"));
                self.indent += 1;
                self.push_scope();
                for st in body {
                    self.emit_stmt(st)?;
                }
                self.pop_scope();
                self.indent -= 1;
                self.line("}");
                self.pop_scope();
            }
            Stmt::Break(_) => self.line("break;"),
            Stmt::Continue(_) => self.line("continue;"),
            Stmt::Block(stmts, _) => {
                self.line("{");
                self.indent += 1;
                self.push_scope();
                for st in stmts {
                    self.emit_stmt(st)?;
                }
                self.pop_scope();
                self.indent -= 1;
                self.line("}");
            }
            // A statement-position `match` (arms run for effect) routes through `emit_match`'s
            // if-chain (`MatchTarget::Discard`) — the expression emitter's `match (true)` form
            // cannot host statement arm bodies (`echo …` — the printLine emission — is a PHP
            // statement; inside a match-expression arm it is a parse error).
            Stmt::Expr(
                Expr::Match {
                    scrutinee, arms, ..
                },
                _,
            )
            | Stmt::Discard(
                Expr::Match {
                    scrutinee, arms, ..
                },
                _,
            ) => {
                self.emit_match(scrutinee, arms, MatchTarget::Discard)?;
            }
            Stmt::Expr(e, _) | Stmt::Discard(e, _) => {
                let s = self.emit_expr(e)?;
                self.line(&format!("{s};"));
            }
            // `throw e;` → PHP `throw $e;` (M-faults 2b). The thrown value is an `Error` subtype,
            // which transpiled to a `\Exception` subclass (Task 2b.2), so it is a valid PHP throwable.
            Stmt::Throw { value, .. } => {
                let e = self.emit_expr(value)?;
                self.line(&format!("throw {e};"));
            }
            // `try { } catch (T e) { } … [finally { }]` → the PHP construct 1:1 (M-faults 2b). Multiple
            // clauses map to multiple PHP `catch`es; a union `catch (A | B e)` → PHP 8's `catch (A | B
            // $e)`. The `throws` declaration is erased (no `@throws` docblock — keeps the output minimal
            // and byte-identical). `?`-throws was already erased to the bare call by the checker (2b.3).
            Stmt::Try {
                body,
                catches,
                finally_block,
                ..
            } => {
                self.line("try {");
                self.indent += 1;
                self.push_scope();
                for st in body {
                    self.emit_stmt(st)?;
                }
                self.pop_scope();
                self.indent -= 1;
                for clause in catches {
                    self.line(&format!(
                        "}} catch ({} ${}) {{",
                        self.php_catch_type(&clause.ty),
                        clause.name
                    ));
                    self.indent += 1;
                    self.push_scope();
                    self.declare(&clause.name);
                    // T6d: the caught value's type is its exception class — so `e.message` field
                    // reads in the handler resolve.
                    self.declare_kind(&clause.name, kind_of_type(&clause.ty));
                    for st in &clause.body {
                        self.emit_stmt(st)?;
                    }
                    self.pop_scope();
                    self.indent -= 1;
                }
                if let Some(fb) = finally_block {
                    self.line("} finally {");
                    self.indent += 1;
                    self.push_scope();
                    for st in fb {
                        self.emit_stmt(st)?;
                    }
                    self.pop_scope();
                    self.indent -= 1;
                }
                self.line("}");
            }
            // Let-destructuring (Phase 1 slice 5). Spill the init to a fresh `$__phorj_d{N}` temp, then:
            // a STRUCT pattern reads each public PHP property (`$d->field`) into its binder; a LIST
            // pattern emits the (diverging) `else` guarded by a `count(...)` mismatch, then PHP's native
            // list assignment `[$a, $b] = $d`. The temp avoids re-evaluating a side-effecting init.
            Stmt::Destructure {
                pat,
                init,
                else_block,
                ..
            } => {
                use crate::ast::DestructurePat;
                let e = self.emit_expr(init)?;
                let kinds = self.destructure_kinds(pat, init); // UNTYPED-CHECKED-OPERAND
                let tmp = format!("__phorj_d{}", self.tmp);
                self.tmp += 1;
                self.line(&format!("${tmp} = {e};"));
                match pat {
                    DestructurePat::Struct { fields, .. } => {
                        for (f, k) in fields.iter().zip(kinds) {
                            self.declare(&f.binding);
                            self.declare_kind(&f.binding, k);
                            self.line(&format!("${} = ${tmp}->{};", f.binding, f.field));
                        }
                    }
                    DestructurePat::List { binders, .. } => {
                        if let Some(eb) = else_block {
                            self.line(&format!("if (count(${tmp}) !== {}) {{", binders.len()));
                            self.indent += 1;
                            self.push_scope();
                            for st in eb {
                                self.emit_stmt(st)?;
                            }
                            self.pop_scope();
                            self.indent -= 1;
                            self.line("}");
                        }
                        let targets: Vec<String> = binders
                            .iter()
                            .zip(kinds)
                            .map(|((name, _), k)| {
                                self.declare(name);
                                self.declare_kind(name, k);
                                format!("${name}")
                            })
                            .collect();
                        self.line(&format!("[{}] = ${tmp};", targets.join(", ")));
                    }
                    // DEC-288: tuple destructuring — irrefutable positional reads over the erased
                    // runtime array (PHP list assignment), no length-check / `else`.
                    DestructurePat::Tuple { binders, .. } => {
                        let targets: Vec<String> = binders
                            .iter()
                            .zip(kinds)
                            .map(|((_, name, _), k)| {
                                self.declare(name);
                                self.declare_kind(name, k);
                                format!("${name}")
                            })
                            .collect();
                        self.line(&format!("[{}] = ${tmp};", targets.join(", ")));
                    }
                }
            }
        }
        Ok(())
    }

    /// Render a C-`for` init/step clause inline (no trailing `;`, no newline) for the PHP for-header
    /// (M-mut.3). The clause is a `VarDecl` (`$i = …`), an `Assign`/compound-assign desugar (`$i =
    /// …`), or a bare expression.
    pub(super) fn emit_for_clause(&mut self, s: &Stmt) -> Result<String, String> {
        Ok(match s {
            Stmt::VarDecl { ty, name, init, .. } => {
                let e = self.emit_expr(init)?;
                self.declare(name);
                let kind = match kind_of_type(ty) {
                    OpKind::Other => self.expr_kind(init),
                    k => k,
                };
                self.declare_kind(name, kind); // UNTYPED-CHECKED-OPERAND
                format!("${name} = {e}")
            }
            Stmt::Assign { target, value, .. } => {
                let lhs = match target {
                    Expr::Ident(n, _) => format!("${n}"),
                    // DEC-255: `emit_lvalue` keeps an index target bare (see the sibling Assign arm).
                    Expr::Index { .. } | Expr::Member { .. } => self.emit_lvalue(target)?,
                    _ => unreachable!("checker rejects other assignment targets"),
                };
                let e = self.emit_expr(value)?;
                format!("{lhs} = {e}")
            }
            Stmt::Expr(e, _) => self.emit_expr(e)?,
            // A compound step whose place binds parts once (`checker::lower_compound_assigns`): the
            // bindings then the assignment, comma-joined, which PHP runs left to right.
            Stmt::Block(parts, _) => parts
                .iter()
                .map(|p| self.emit_for_clause(p))
                .collect::<Result<Vec<_>, _>>()?
                .join(", "),
            _ => unreachable!(
                "c-for init/step is a decl, assignment, expression or lowered compound"
            ),
        })
    }
}
