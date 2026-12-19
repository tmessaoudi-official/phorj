//! PHP lifter — statement and expression-statement lifting.

use super::*;

impl Lifter {
    // ── statements ──

    pub(in crate::lift::lifter) fn lift_block(
        &mut self,
        stmts: &[php::PhpStmt],
        declared: &mut HashSet<String>,
    ) -> Result<Vec<Stmt>, String> {
        let mut out = Vec::new();
        for s in stmts {
            out.extend(self.lift_stmt(s, declared)?);
        }
        Ok(out)
    }

    pub(in crate::lift::lifter) fn lift_stmt(
        &mut self,
        s: &php::PhpStmt,
        declared: &mut HashSet<String>,
    ) -> Result<Vec<Stmt>, String> {
        // Row 4l-b2 (DEC-554): a captures `preg_match` hoists its `RegexMatch?` in front.
        #[cfg(feature = "regex")]
        if let Some(hoisted) = super::super::preg::hoist(s, declared) {
            let (decl, rest) = hoisted?;
            let mut out = vec![decl];
            // A bare `preg_match_all(…);` leaves nothing behind once its matches are hoisted.
            if !matches!(&rest, php::PhpStmt::Block(b) if b.is_empty()) {
                out.extend(self.lift_stmt(&rest, declared)?);
            }
            return Ok(out);
        }
        Ok(match s {
            php::PhpStmt::Return(e) => {
                vec![Stmt::Return {
                    value: e.as_ref().map(lift_expr).transpose()?,
                    span: SP,
                }]
            }
            php::PhpStmt::Expr(e) => self.lift_expr_stmt(e, declared)?,
            php::PhpStmt::Echo(args) => {
                super::super::note_console();
                let mut out = Vec::new();
                for a in args {
                    out.push(Stmt::Expr(console_print(echo_arg(a)?), SP));
                }
                out
            }
            php::PhpStmt::If {
                cond,
                then,
                elifs,
                els,
            } => {
                let mut else_block = match els {
                    Some(b) => Some(self.lift_block(b, declared)?),
                    None => None,
                };
                for (c, body) in elifs.iter().rev() {
                    else_block = Some(vec![Stmt::If {
                        cond: lift_expr(c)?,
                        bind: None,
                        guard: None,
                        then_block: self.lift_block(body, declared)?,
                        else_block,
                        span: SP,
                    }]);
                }
                vec![Stmt::If {
                    cond: lift_expr(cond)?,
                    bind: None,
                    guard: None,
                    then_block: self.lift_block(then, declared)?,
                    else_block,
                    span: SP,
                }]
            }
            php::PhpStmt::While { cond, body } => vec![Stmt::While {
                cond: lift_expr(cond)?,
                body: self.lift_block(body, declared)?,
                post_cond: false,
                span: SP,
            }],
            php::PhpStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                let init = match init {
                    Some(e) => Some(Box::new(self.lift_for_clause(e, declared)?)),
                    None => None,
                };
                let step = match step {
                    Some(e) => Some(Box::new(self.lift_for_clause(e, declared)?)),
                    None => None,
                };
                vec![Stmt::CFor {
                    init,
                    cond: cond.as_ref().map(lift_expr).transpose()?,
                    step,
                    body: self.lift_block(body, declared)?,
                    span: SP,
                }]
            }
            php::PhpStmt::Foreach {
                array,
                value: php::PhpForeachValue::Tuple(binders),
                body,
                ..
            } => self.lift_tuple_foreach(array, binders, body, declared)?, // row 5v
            php::PhpStmt::Foreach {
                array,
                key,
                value: php::PhpForeachValue::Var(value),
                body,
            } => {
                // A-6 gave Phorj's for-in element-type inference, so a keyless PHP `foreach
                // ($xs as $v)` lifts to the idiomatic `foreach (xs as v)` (printed from a
                // `Type::Infer` for-in). DEC-248 gave Phorj the two-binding key form, so
                // `foreach ($m as $k => $v)` now lifts Tier-1 too (`foreach (m as k => v)`) —
                // the old Tier-2 rejection is retired.
                // DEC-515: the binder inherits the ELEMENT shape of the collection being
                // iterated — `foreach ($rows as $row)` over a `list<array{bp: int}>` makes `$row`
                // a `(bp: int)`, which is what turns `$row['bp']` into `row.bp`. The binding lasts
                // for the body and not one statement longer: `leave_binder` runs before the `?` so
                // a body that fails to lift still unwinds it, and a later `$row` in the same
                // function answers to its own shape again (`lifter::shapes`).
                let iter = lift_expr(array)?;
                let scope = super::super::enter_binder(&iter, array, value);
                let lifted = self.lift_block(body, declared);
                super::super::leave_binder(scope);
                vec![Stmt::For {
                    ty: Type::Infer(SP),
                    name: key.clone().unwrap_or_else(|| value.clone()),
                    val: key.as_ref().map(|_| (Type::Infer(SP), value.clone())),
                    iter,
                    body: lifted?,
                    span: SP,
                }]
            }
            php::PhpStmt::Break => vec![Stmt::Break(SP)],
            php::PhpStmt::Continue => vec![Stmt::Continue(SP)],
            php::PhpStmt::Throw(e) => vec![Stmt::Throw {
                value: lift_expr(e)?,
                span: SP,
            }],
            // LIFT-TRY: `try`/`catch`/`finally` maps 1:1 — phorj has the same three parts, so nothing is
            // approximated. A catch's binding scope is its own body, matching PHP.
            php::PhpStmt::Try {
                body,
                catches,
                finally_block,
            } => {
                let mut lifted_catches: Vec<crate::ast::CatchClause> = Vec::new();
                for c in catches {
                    // A union catch keeps every member: `catch (A | B $e)` is `catch (A | B e)`, not a
                    // silent narrowing to the first type.
                    let ty = lift_catch_type(&c.types);
                    // PHP 8 allows `catch (T)` with no variable. phorj's `CatchClause` always binds a
                    // name, so an unused one is synthesised — `_` is not a legal ident here, and
                    // inventing a name is visible in the draft, which a lift is meant to be.
                    let name = c.var.clone().unwrap_or_else(|| "ignored".to_string());
                    let mut inner = declared.clone();
                    inner.insert(name.clone());
                    let _caught = super::super::throws::enter_catch(&name); // row 4j3
                    lifted_catches.push(crate::ast::CatchClause {
                        ty,
                        name,
                        body: self.lift_block(&c.body, &mut inner)?,
                        span: SP,
                    });
                }
                let fin = match finally_block {
                    Some(f) => Some(self.lift_block(f, &mut declared.clone())?),
                    None => None,
                };
                // Row 4j2(b): the catches cover the BODY's calls, and only the body's.
                let body = {
                    let _try = super::super::throws::enter_try(
                        &catches
                            .iter()
                            .flat_map(|c| c.types.clone())
                            .collect::<Vec<_>>(),
                    );
                    self.lift_block(body, &mut declared.clone())?
                };
                vec![Stmt::Try {
                    body,
                    catches: lifted_catches,
                    finally_block: fin,
                    span: SP,
                }]
            }
            php::PhpStmt::Block(stmts) => {
                vec![Stmt::Block(self.lift_block(stmts, declared)?, SP)]
            }
        })
    }

    /// A PHP expression statement: an assignment becomes a Phorj `var`-decl (first time) or
    /// `Stmt::Assign` (thereafter); `$i++`/`$x += e` desugar; anything else is an `Expr` statement.
    pub(in crate::lift::lifter) fn lift_expr_stmt(
        &mut self,
        e: &php::PhpExpr,
        declared: &mut HashSet<String>,
    ) -> Result<Vec<Stmt>, String> {
        // twes row T1: a ternary whose value is discarded is an `if` statement (`ternary_stmt.rs`).
        if let php::PhpExpr::Ternary {
            cond,
            then: Some(then),
            els,
        } = e
        {
            return self.lift_ternary_stmt(cond, then, els, declared);
        }
        Ok(vec![self.lift_assign_like(e, declared)?])
    }

    pub(in crate::lift::lifter) fn lift_assign_like(
        &mut self,
        e: &php::PhpExpr,
        declared: &mut HashSet<String>,
    ) -> Result<Stmt, String> {
        match e {
            // DEC-510: `[$a, $b] = pair();` → `var (a, b) = pair();`. Every binder is DECLARED by the
            // destructure, so they are seeded into `declared` — otherwise a later assignment to one
            // would re-declare it and the draft would fail `E-SHADOW-LOCAL`, the same trap the
            // top-level `declared` set exists to avoid.
            php::PhpExpr::Destructure { binders, value } => {
                for b in binders {
                    declared.insert(b.clone());
                }
                Ok(Stmt::Destructure {
                    pat: crate::ast::DestructurePat::Tuple {
                        binders: binders.iter().map(|b| (None, b.clone(), SP)).collect(),
                        span: SP,
                    },
                    init: lift_expr(value)?,
                    else_block: None,
                    span: SP,
                })
            }
            php::PhpExpr::Assign { target, value } => {
                if let php::PhpExpr::AppendSlot(base) = target.as_ref() {
                    // `$xs[] = v` → `xs = List.append(xs, v)`: a phorj list is a COW value, so the
                    // append is a reassignment of the whole collection (O(n) per append — the
                    // wave-2 plan's Known findings name it as the twin's expected first loss).
                    let mut elem = lift_expr(value)?;
                    if let php::PhpExpr::Var(name) = base.as_ref() {
                        super::seed::shape_local_write(name, &mut elem, true);
                    }
                    let base = lift_expr(base)?;
                    return Ok(Stmt::Assign {
                        target: base.clone(),
                        value: list_append(base, elem),
                        compound: None,
                        span: SP,
                    });
                }
                if let php::PhpExpr::Var(name) = target.as_ref() {
                    if !declared.contains(name) {
                        declared.insert(name.clone());
                        let ty = declare_local_type(name, value)?;
                        let mut init = lift_expr(value)?;
                        super::seed::shape_local_write(name, &mut init, false);
                        return Ok(Stmt::VarDecl {
                            ty,
                            name: name.clone(),
                            init,
                            mutable: true, // PHP locals are freely reassignable
                            span: SP,
                        });
                    }
                    let mut v = lift_expr(value)?;
                    super::seed::shape_local_write(name, &mut v, false);
                    return Ok(Stmt::Assign {
                        target: lift_expr(target)?,
                        value: v,
                        compound: None,
                        span: SP,
                    });
                }
                let mut v = lift_expr(value)?;
                // Row 4p: `$xs[$k] = v` writes ONE element of `$xs`, shaped like an append.
                if let php::PhpExpr::Index { base, .. } = target.as_ref() {
                    if let php::PhpExpr::Var(name) = base.as_ref() {
                        super::seed::shape_local_write(name, &mut v, true);
                    }
                }
                Ok(Stmt::Assign {
                    target: lift_expr(target)?,
                    value: v,
                    compound: None,
                    span: SP,
                })
            }
            php::PhpExpr::CompoundAssign { target, op, value } => {
                // `x op= e` → `x = x op e`; `x /= e` is float division (row 5g, DEC-523/529).
                let t = lift_expr(target)?;
                let value = if *op == php::PhpBinOp::Div {
                    float_division(target, t, value, lift_expr(value)?)
                } else {
                    Expr::Binary {
                        op: lift_binop(*op)?,
                        lhs: Box::new(t),
                        rhs: Box::new(lift_expr(value)?),
                        span: SP,
                    }
                };
                Ok(Stmt::Assign {
                    target: lift_expr(target)?,
                    value,
                    compound: None,
                    span: SP,
                })
            }
            php::PhpExpr::IncDec { target, inc, .. } => {
                // `x++`/`x--` → `x = x +/- 1`.
                let t = lift_expr(target)?;
                Ok(Stmt::Assign {
                    target: lift_expr(target)?,
                    value: Expr::Binary {
                        op: if *inc { BinaryOp::Add } else { BinaryOp::Sub },
                        lhs: Box::new(t),
                        rhs: Box::new(Expr::Int(1, SP)),
                        span: SP,
                    },
                    compound: None,
                    span: SP,
                })
            }
            // Row 5f: `usort($xs, $cmp);` has a meaning only as a statement.
            // DEC-538: `array_unshift($v, ...$xs);` likewise.
            other => match crate::lift::lifter::array_fns::lift_usort_stmt(other)
                .or_else(|| crate::lift::lifter::spread::lift_unshift_stmt(other))
            {
                Some(lifted) => lifted,
                None => Ok(Stmt::Expr(lift_expr(other)?, SP)),
            },
        }
    }

    /// Lift a single PHP expression used as a C-`for` init/step clause into one Phorj statement.
    pub(in crate::lift::lifter) fn lift_for_clause(
        &mut self,
        e: &php::PhpExpr,
        declared: &mut HashSet<String>,
    ) -> Result<Stmt, String> {
        self.lift_assign_like(e, declared)
    }
}

/// The phorj `Type` for a PHP catch clause's type list.
///
/// A PHP builtin exception maps to phorj's standard taxonomy (DEC-421 —
/// `\RuntimeException` → `RuntimeError`), which is what makes a lifted error path actually TYPE-CHECK
/// rather than merely parse. An unmapped class keeps its own name with the root `\` stripped, and the
/// caller marks it with a `// CANNOT LIFT:` note — a framework exception is left visibly for the human
/// instead of being coerced into the nearest phorj type.
///
/// A union of two or more becomes a phorj union, so `catch (A | B $e)` does not silently narrow.
fn lift_catch_type(types: &[String]) -> Type {
    let named = |t: &String| Type::Named {
        name: super::super::exceptions::phorj_error_name(t),
        args: Vec::new(),
        span: SP,
    };
    match types {
        [one] => named(one),
        many => Type::Union(many.iter().map(named).collect(), SP),
    }
}

/// LIFT-ECHO-INT — the argument of an `echo`, lifted so the draft CHECKS. PHP's `echo` coerces;
/// `Output.print` takes a `string` — so `echo half($n);` used to lift to `Output.print(half(n))`, a
/// type error. The lifter tracks no types, and does not need to here: an INTERPOLATION accepts every
/// printable scalar, so in echo position the whole argument becomes one — a `.`-concat chain is
/// flattened into its parts (string literals inline, everything else as `{expr}`), an int/bool literal
/// becomes the text PHP would print (`true` → `1`, `false` → nothing), and a string literal or an
/// existing interpolation is kept exactly as written.
///
/// Lane L1c (2026-09-07) dropped the BARE-VARIABLE carve-out. `echo $x;` used to stay
/// `Output.print(x)` on the grounds that a string variable is the common case — but that is a GUESS
/// about a type the lifter cannot see, and it is wrong the moment the variable is an int, which is
/// exactly what a lifted positional shape produces (`[$n, $label] = pair(7); echo $n;`). Wrapping is
/// correct for BOTH: `"{x}"` prints a string variable unchanged. The same two-halves-disagree class
/// as the tuple-literal seed — a draft that lifts and then fails `phg check`.
fn echo_arg(e: &php::PhpExpr) -> Result<Expr, String> {
    use crate::ast::StrPart;
    fn parts(e: &php::PhpExpr, out: &mut Vec<StrPart>) -> Result<(), String> {
        match e {
            php::PhpExpr::Str(s) => out.push(StrPart::Literal(s.clone())),
            php::PhpExpr::Interp(ps) => {
                for p in ps {
                    match p {
                        php::PhpStrPart::Lit(s) => out.push(StrPart::Literal(s.clone())),
                        php::PhpStrPart::Expr(x) => {
                            out.push(StrPart::Expr(Box::new(lift_expr(x)?)))
                        }
                    }
                }
            }
            php::PhpExpr::Binary {
                op: php::PhpBinOp::Concat,
                left,
                right,
            } => {
                parts(left, out)?;
                parts(right, out)?;
            }
            php::PhpExpr::Int(i) => out.push(StrPart::Literal(i.to_string())),
            php::PhpExpr::Bool(true) => out.push(StrPart::Literal("1".into())),
            php::PhpExpr::Bool(false) | php::PhpExpr::Null => {}
            other => out.push(StrPart::Expr(Box::new(lift_expr(other)?))),
        }
        Ok(())
    }
    // Kept as written: a string literal or an interpolation (`echo "hi";` stays
    // `Output.print("hi")`) — both are already strings, so wrapping them would only add noise.
    // EVERYTHING else, a bare variable included, is flattened into ONE interpolation.
    if matches!(e, php::PhpExpr::Str(_) | php::PhpExpr::Interp(_)) {
        return lift_expr(e);
    }
    let mut out = Vec::new();
    parts(e, &mut out)?;
    Ok(Expr::Str(out, SP))
}

/// The type a local's FIRST assignment declares it with (DEC-515, row 5d). A `@var` that names a
/// keyed shape — the local itself, or its elements — is registered for the reads and writes that
/// follow, and kept on the declaration unless the initializer already spells it (`new List<T>()`
/// for an empty literal). Every other local stays `var` (DEC-166: nothing is inferred).
fn declare_local_type(name: &str, value: &php::PhpExpr) -> Result<Type, String> {
    match value {
        php::PhpExpr::EmptyColl(ty) => {
            super::super::shapes::declare_local_shape(name, &lift_type(ty)?);
            Ok(Type::Infer(SP))
        }
        php::PhpExpr::Declared { ty, .. } => match lift_type(ty) {
            Ok(t) if super::super::shapes::declare_local_shape(name, &t) => Ok(t),
            _ => Ok(Type::Infer(SP)),
        },
        _ => Ok(Type::Infer(SP)),
    }
}
