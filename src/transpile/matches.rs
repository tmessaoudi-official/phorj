//! PHP transpiler — matches (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;

/// A pattern's lowering: the boolean `tests` to conjoin (empty = unconditional) and the
/// `(php-var, access-expr)` bindings it introduces. Returned by `classify_pattern`.
type Classified = (Vec<String>, Vec<(String, String)>);

impl Transpiler {
    /// T1: a *value* `match` whose arms are all literals (`int`/`float`/`string`/`bool`/`null`),
    /// plus at most one trailing catch-all (a wildcard `_` or a bare binding) and no `when` guards,
    /// lowers to a native PHP `match` expression — the idiomatic, modern form, replacing the verbose
    /// `if/elseif` chain (and, in expression position, the IIFE). Returns the full
    /// `match (subject) { … }` string, or `None` if any arm is a variant/type/struct pattern, carries
    /// a guard, or a catch-all isn't the last arm — those keep the `instanceof` `emit_match` path.
    ///
    /// Strict equality: PHP `match` compares arm values with `===`, exactly mirroring Phorj's literal
    /// patterns (`classify_pattern` already emits `=== <lit>`), so the branch taken is byte-identical.
    /// A bare-binding catch-all is assigned *inside the subject* (`match ($x = E)`), so the `default`
    /// arm body can reference it while `E` is evaluated once — and this works in both statement and
    /// expression position (no preceding statement needed). An exhaustive literal set (no catch-all)
    /// emits no `default`; PHP then throws `\UnhandledMatchError` on the unreachable no-match, the same
    /// defensive behavior as the if-chain's terminal `throw`.
    pub(super) fn try_native_match(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
    ) -> Result<Option<String>, String> {
        // Eligibility scan (no emission): every arm is a literal, except at most one *trailing*
        // catch-all. A guard, or a catch-all that isn't last (which would let later arms run under
        // PHP's position-independent `default` — diverging from Phorj's first-match-wins), bails out.
        let mut catch_all_binding: Option<&str> = None;
        for (i, arm) in arms.iter().enumerate() {
            if arm.guard.is_some() {
                return Ok(None);
            }
            match &arm.pattern {
                Pattern::Int(..)
                | Pattern::Float(..)
                | Pattern::Str(..)
                | Pattern::Bool(..)
                | Pattern::Null(_) => {}
                Pattern::Wildcard(_) => {
                    if i != arms.len() - 1 {
                        return Ok(None);
                    }
                }
                Pattern::Binding { name, .. } => {
                    if i != arms.len() - 1 {
                        return Ok(None);
                    }
                    catch_all_binding = Some(name);
                }
                // Variant/type/struct → `instanceof` path (T2/the if-chain). A decimal pattern is
                // scale-insensitive numeric equality (`1.5d` matches `1.50d`), which a PHP `switch`
                // (strict-ish `===` over its cases) would NOT honor — so route it to the if-chain,
                // which emits an explicit loose `==` test (M-NUM S1).
                Pattern::Variant { .. }
                | Pattern::Type { .. }
                | Pattern::Struct { .. }
                | Pattern::Decimal { .. } => {
                    return Ok(None);
                }
            }
        }
        // Eligible: emit. A fresh scope holds the optional catch-all binding (so the body resolves it
        // to `$name`); the binding is assigned in the subject so it's live in the `default` arm.
        let subj = self.emit_expr(scrutinee)?;
        self.push_scope();
        let subject = match catch_all_binding {
            Some(name) => {
                self.declare(name);
                // T6b: the catch-all binds the scrutinee value, so it shares its operand kind
                // (`match n { 0 => …, x => x + 1 }` — `x` is `n`'s kind).
                let k = self.expr_kind(scrutinee);
                self.declare_kind(name, k);
                format!("${name} = {subj}")
            }
            None => subj,
        };
        let mut out = format!("match ({subject}) {{");
        let mut has_default = false;
        for arm in arms {
            let label = match &arm.pattern {
                Pattern::Int(n, _) => format!("{n}"),
                Pattern::Float(x, _) => format!("{x:?}"),
                Pattern::Str(s, _) => format!("\"{}\"", php_escape(s)),
                Pattern::Bool(b, _) => format!("{b}"),
                Pattern::Null(_) => "null".to_string(),
                Pattern::Wildcard(_) | Pattern::Binding { .. } => "default".to_string(),
                // Eligibility scan already excluded these.
                _ => unreachable!("non-literal arm survived the native-match eligibility scan"),
            };
            if label == "default" {
                has_default = true;
            }
            let body = self.emit_expr(&arm.body)?;
            out.push_str(&format!(" {label} => {body},"));
        }
        if !has_default {
            // Same DEC-361 reason as `try_match_true`: PHP's native `match` supplies its own
            // "Unhandled match case …" message, which is neither Rust leg's body.
            out.push_str(&format!(
                " default => throw new \\UnhandledMatchError(\"{}\"),",
                crate::value::faults::FAULT_NON_EXHAUSTIVE_MATCH
            ));
        }
        out.push_str(" }");
        self.pop_scope();
        Ok(Some(out))
    }

    /// T2: lower any `match` to a native PHP `match (true) { <cond> => <body>, … }` expression, for
    /// use in *expression* position (replacing the IIFE). Each arm's pattern is classified into the
    /// same boolean `tests` + `(var, access)` bindings the if-chain uses; the bindings ride into the
    /// condition as `(($x = access) || true)` conjuncts (the proven guarded-arm technique), so the
    /// arm body — a PHP expression — can reference them without a preceding statement. A `when` guard
    /// appends `&& (guard)`. An unguarded wildcard catch-all has an empty condition → `default`; an
    /// unguarded bare-binding catch-all becomes `(($x = subj) || true)` (always true, and binds).
    ///
    /// Statement-position matches keep the `if/elseif` chain (`emit_match`): PHP `if` is a statement
    /// and `match` is an expression, so each position uses PHP's natural construct. Returns `None`
    /// only when an unguarded catch-all isn't the last arm — PHP's `default` is position-independent,
    /// so a non-terminal catch-all would diverge from Phorj's first-match-wins (caller keeps the IIFE).
    pub(super) fn try_match_true(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
    ) -> Result<Option<String>, String> {
        for (i, arm) in arms.iter().enumerate() {
            let is_catch_all =
                matches!(arm.pattern, Pattern::Wildcard(_) | Pattern::Binding { .. })
                    && arm.guard.is_none();
            if is_catch_all && i != arms.len() - 1 {
                return Ok(None);
            }
        }
        let subj = self.emit_expr(scrutinee)?;
        let subj_kind = self.expr_kind(scrutinee);
        // Bind the scrutinee ONCE (MATCH-EXPR-SCRUTINEE-REEVALUATED): `subj` is spliced into every
        // arm's tests and binding accesses, so a side-effecting scrutinee ran once per arm tried on
        // the PHP leg while the Rust legs evaluate it once. Expression position allows no statement,
        // so the temp is assigned in the `match` subject, which PHP evaluates first and exactly once:
        // `(($__mN = …) || true)` is `true`. A plain variable is read as it is.
        let (subj, subject) = if is_plain_php_var(&subj) {
            (subj, "true".to_string())
        } else {
            self.tmp += 1;
            let v = format!("$__m{}", self.tmp);
            let subject = format!("(({v} = {subj}) || true)");
            (v, subject)
        };
        let mut out = format!("match ({subject}) {{");
        let mut has_default = false;
        for arm in arms {
            self.push_scope();
            let (tests, binds) = self.classify_pattern(&arm.pattern, &subj, &subj_kind)?;
            for (name, _) in &binds {
                self.declare(name);
            }
            // T6b: top-level catch-all binding takes the scrutinee's operand kind.
            if let Pattern::Binding { name, .. } = &arm.pattern {
                let k = self.expr_kind(scrutinee);
                self.declare_kind(name, k);
            }
            let guard = match &arm.guard {
                Some(g) => Some(self.emit_expr(g)?),
                None => None,
            };
            let body = self.emit_expr(&arm.body)?;
            let mut parts: Vec<String> = tests.clone();
            for (name, access) in &binds {
                parts.push(format!("((${name} = {access}) || true)"));
            }
            if let Some(g) = &guard {
                parts.push(format!("({g})"));
            }
            let label = if parts.is_empty() {
                "default".to_string()
            } else {
                parts.join(" && ")
            };
            if label == "default" {
                has_default = true;
            }
            out.push_str(&format!(" {label} => {body},"));
            self.pop_scope();
        }
        if !has_default {
            // DEC-361: without a `default`, PHP's native `match` throws its OWN message —
            // "Unhandled match case true", a THIRD spelling of a body both Rust legs give as
            // FAULT_NON_EXHAUSTIVE_MATCH. `throw` is an expression in PHP 8, so a throwing `default`
            // arm keeps the native `match` form AND the canonical body. Unreachable in well-typed
            // programs (the checker proves exhaustiveness), so stdout is unaffected — this aligns the
            // FAILURE behaviour Invariant 1 also demands.
            out.push_str(&format!(
                " default => throw new \\UnhandledMatchError(\"{}\"),",
                crate::value::faults::FAULT_NON_EXHAUSTIVE_MATCH
            ));
        }
        out.push_str(" }");
        Ok(Some(out))
    }

    /// Emit a `match` as an ordered `instanceof` chain. Each arm yields its body either as
    /// `return …;` or `$target = …;` depending on `target`. Payload vars bind positionally
    /// from the subclass's promoted props. A non-exhaustive chain ends with a defensive
    /// `throw` (the checker already guarantees exhaustiveness).
    pub(super) fn emit_match(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        target: MatchTarget,
    ) -> Result<(), String> {
        // T1: a literal value `match` becomes a native PHP `match` expression in `return`/assign
        // position. Falls through to the `instanceof` if-chain below for variant/type/struct/guarded
        // matches (`try_native_match` returns `None` without emitting the scrutinee in that case).
        // A statement-position match (`Discard`) NEVER takes the native form — its arm bodies emit
        // as statements (`echo …;`), which only the if-chain can host.
        if !matches!(target, MatchTarget::Discard) {
            if let Some(m) = self.try_native_match(scrutinee, arms)? {
                let stmt = match &target {
                    MatchTarget::Return => format!("return {m};"),
                    MatchTarget::Assign(v) => format!("${v} = {m};"),
                    MatchTarget::Discard => unreachable!("guarded above"),
                };
                self.line(&stmt);
                return Ok(());
            }
        }
        let subj = self.emit_expr(scrutinee)?;
        let subj_kind = self.expr_kind(scrutinee);
        // Bind the scrutinee ONCE (audit 2026-07-22, P0): `subj` is spliced into every arm's tests
        // AND every binding access below, so a side-effecting scrutinee (e.g. the DEC-313 `$__fsr`
        // FS-native wrap) would run 2-3× on the PHP leg while the Rust legs evaluate exactly once —
        // a spine divergence. A temp statement is always legal here (the chain emits via
        // `self.line`).
        let subj = {
            self.tmp += 1;
            let v = format!("$__m{}", self.tmp);
            self.line(&format!("{v} = {subj};"));
            v
        };
        let yield_stmt = |t: &MatchTarget, body: &str| match t {
            MatchTarget::Return => format!("return {body};"),
            MatchTarget::Assign(v) => format!("${v} = {body};"),
            // Statement position: the arm body runs for effect (`echo …;` / a void call).
            MatchTarget::Discard => format!("{body};"),
        };
        // Emit one `if (…) {…} elseif (…) {…} … else {…}` chain so exactly one arm runs. Earlier
        // this was a sequence of independent `if`s, which only short-circuited in `Return` position
        // (the `return` exits before the next `if`). In `Assign` position the arms fall through and
        // every subsequent `if` — and the defensive `throw` — was reached unconditionally; chaining
        // with `elseif`/`else` is correct for both targets. A catch-all (`_` / bare binding) is the
        // terminal `else`; otherwise a defensive `else { throw }` closes the (checker-exhaustive) set.
        let mut first = true;
        let mut has_catch_all = false;
        for arm in arms {
            // `if` for the first conditional arm, `elseif` thereafter; an unguarded catch-all uses
            // `else` (or a bare block when first, since a leading `else` is invalid PHP). A `when`
            // guard turns even a `_`/binding arm conditional (it may fall through).
            let cond_kw = if first { "if" } else { "elseif" };
            self.push_scope();
            // Classify the pattern (recursively) into a list of boolean `tests` (joined by `&&`; an
            // empty list = matches unconditionally, i.e. a catch-all) and the bindings it introduces,
            // as `(var, access-expr)` pairs.
            let (tests, binds) = self.classify_pattern(&arm.pattern, &subj, &subj_kind)?;
            // Declare the bindings so the guard and body can reference them.
            for (name, _) in &binds {
                self.declare(name);
            }
            // T6b: a top-level catch-all binding takes the scrutinee's operand kind (nested
            // variant/struct/type bindings are kinded inside `classify_pattern`).
            if let Pattern::Binding { name, .. } = &arm.pattern {
                let k = self.expr_kind(scrutinee);
                self.declare_kind(name, k);
            }
            let guard = match &arm.guard {
                Some(g) => Some(self.emit_expr(g)?),
                None => None,
            };
            self.effect_only = matches!(target, MatchTarget::Discard);
            let body = self.emit_expr(&arm.body)?;
            let yield_s = yield_stmt(&target, &body);
            match guard {
                // Guarded arm: never a catch-all. The guard needs its bindings live, so the binds
                // move into the condition as always-true assignment conjuncts (`(($x = E) || true)`,
                // safe for any value incl. falsy), ahead of the parenthesized guard. The body carries
                // no binds — the condition already assigned them (PHP vars are function-scoped).
                Some(g) => {
                    let mut parts: Vec<String> = tests.clone();
                    for (name, access) in &binds {
                        let lhs = format!("${name}");
                        parts.push(format!("(({lhs} = {access}) || true)"));
                    }
                    parts.push(format!("({g})"));
                    self.line(&format!(
                        "{cond_kw} ({}) {{ {yield_s} }}",
                        parts.join(" && ")
                    ));
                }
                // Unguarded arm: byte-identical to the pre-guard emission.
                None => {
                    let body_binds: String = binds
                        .iter()
                        .map(|(name, access)| format!("${name} = {access}; "))
                        .collect();
                    if tests.is_empty() {
                        has_catch_all = true;
                        let else_kw = if first { "" } else { "else " };
                        self.line(&format!("{else_kw}{{ {body_binds}{yield_s} }}"));
                        // The chain ends here: an arm after an unguarded catch-all never runs
                        // (W-MATCH-UNREACHABLE), and PHP rejects an `elseif` after `else` or a bare
                        // block (R9-AE-12).
                        self.pop_scope();
                        break;
                    } else {
                        self.line(&format!(
                            "{cond_kw} ({}) {{ {body_binds}{yield_s} }}",
                            tests.join(" && ")
                        ));
                    }
                }
            }
            self.pop_scope();
            first = false;
        }
        // (classify_pattern is defined below.)
        if !has_catch_all {
            // Defensive terminal arm: the checker guarantees exhaustiveness, so this is unreachable
            // in well-typed programs — but as the chain's `else` it must never fall through to the
            // assignment/return below it (the former independent-`if` form let it run unconditionally
            // in `Assign` position). `first` is only still true for an arm-less match (checker-forbidden).
            let else_kw = if first { "" } else { "else " };
            // The message is the CANONICAL body, never PHP's default (DEC-361). `new
            // \UnhandledMatchError()` with no argument has an EMPTY `getMessage()`, while both Rust legs
            // say "non-exhaustive match at runtime" — a fault-body drift that had ALREADY happened here,
            // precisely because PHP has a built-in for this fault and the built-in looked sufficient.
            self.line(&format!(
                "{else_kw}{{ throw new \\UnhandledMatchError(\"{}\"); }}",
                crate::value::faults::FAULT_NON_EXHAUSTIVE_MATCH
            ));
        }
        Ok(())
    }

    /// Recursively lower a pattern against a PHP subject expression `subj` into a list of boolean
    /// `tests` (conjoined with `&&` at the call site; empty = unconditional) and `(var, access)`
    /// bindings. Nesting composes: a struct/variant field recurses with `subj->field` as its subject,
    /// so `Line { from: Point { x, y }, to }` yields an `instanceof` per struct level plus a bind per
    /// leaf — mirroring the interpreter's recursive `match_pattern` and the compiler's path walk.
    fn classify_pattern(
        &mut self,
        pat: &Pattern,
        subj: &str,
        subj_kind: &OpKind,
    ) -> Result<Classified, String> {
        Ok(match pat {
            Pattern::Wildcard(_) => (Vec::new(), Vec::new()),
            Pattern::Binding { name, .. } => (Vec::new(), vec![(name.clone(), subj.to_string())]),
            // `null` arm over an optional scrutinee (M3 S2.6) → a strict `=== null` test.
            Pattern::Null(_) => (vec![format!("{subj} === null")], Vec::new()),
            // Literal patterns — a strict `=== <literal>` test (type + value), mirroring the
            // interpreter's exact value match so the branch taken is byte-identical.
            Pattern::Int(n, _) => (vec![format!("{subj} === {n}")], Vec::new()),
            Pattern::Float(x, _) => (vec![format!("{subj} === {x:?}")], Vec::new()),
            // A decimal pattern is numeric equality, as `==` is: `1.5d` matches `1.50d` and the int of its
            // value. PHP's own `==` reads both as floats, and takes `true` for any of them.
            Pattern::Decimal {
                unscaled, scale, ..
            } => {
                self.gates.uses_dec_cmp = true;
                let bs = if self.namespaced { "\\" } else { "" };
                let lit = crate::value::fmt_decimal(*unscaled, *scale);
                let test = match subj_kind {
                    OpKind::Decimal => format!("{bs}__phorj_dec_cmp({subj}, \"{lit}\") === 0"),
                    _ => format!(
                        "(is_string({subj}) || is_int({subj})) && {bs}__phorj_dec_cmp((string){subj}, \"{lit}\") === 0"
                    ),
                };
                (vec![test], Vec::new())
            }
            Pattern::Str(s, _) => (
                vec![format!("{subj} === \"{}\"", php_escape(s))],
                Vec::new(),
            ),
            Pattern::Bool(b, _) => (vec![format!("{subj} === {b}")], Vec::new()),
            // M-RT S4 type pattern → an `instanceof` test, binding the narrowed value. M-RT S6c.3: a
            // decomposed-MI ancestor tests `I<name>` via `type_pos_ref`.
            Pattern::Type {
                type_name, binding, ..
            } => {
                // Wave A: a PRIMITIVE type-pattern transpiles to PHP's `is_int`/`is_float`/`is_string`/
                // `is_bool`/`is_null` — byte-identical to the interpreter/VM `Value`-variant dispatch.
                // A class/interface pattern stays an `instanceof` (M-RT S4; S6c.3 decomposed-MI ancestor).
                let (test, kind) = match type_name.as_str() {
                    "int" => (format!("is_int({subj})"), OpKind::Int),
                    "float" => (format!("is_float({subj})"), OpKind::Float),
                    "string" => (format!("is_string({subj})"), OpKind::Str),
                    "bool" => (format!("is_bool({subj})"), OpKind::Bool),
                    "null" => (format!("is_null({subj})"), OpKind::Other),
                    _ => {
                        let tref = self.type_pos_ref(type_name);
                        (
                            format!("{subj} instanceof {tref}"),
                            OpKind::Class(type_name.clone()),
                        )
                    }
                };
                let binds = match binding {
                    Some(name) => {
                        // T6b: the narrowed binding is the tested type → member reads on it resolve.
                        self.declare_kind(name, kind);
                        vec![(name.clone(), subj.to_string())]
                    }
                    None => Vec::new(),
                };
                (vec![test], binds)
            }
            Pattern::Variant {
                name: vname,
                fields: pats,
                enum_qualifier,
                ..
            } => {
                // DEC-329.3: the canonical qualifier (always `Some` post-`qualify_variants`) keys
                // the (enum, variant)-precise tables; the bare-owner map is the documented fallback.
                let en = enum_qualifier
                    .clone()
                    .or_else(|| self.variant_owner.get(vname).cloned())
                    .unwrap_or_default();
                let key = (en.clone(), vname.clone());
                let props = self.variant_fields.get(&key).cloned().unwrap_or_default();
                let mut tests = vec![format!(
                    "{subj} instanceof {}",
                    self.variant_ref(&en, vname)
                )];
                let mut binds = Vec::new();
                for (i, fp) in pats.iter().enumerate() {
                    let prop = props
                        .get(i)
                        .ok_or("transpile error: variant pattern arity mismatch")?;
                    // T6b: a direct payload binding takes the variant field's declared kind, a
                    // generic enum's with the scrutinee's type arguments substituted (`payload_kind`).
                    let k = self.payload_kind(&en, vname, i, subj_kind);
                    if let Pattern::Binding { name, .. } = fp {
                        self.declare_kind(name, k.clone());
                    }
                    let (t, b) = self.classify_pattern(fp, &format!("{subj}->{prop}"), &k)?;
                    tests.extend(t);
                    binds.extend(b);
                }
                (tests, binds)
            }
            // S5.2 struct pattern → an `instanceof` test plus each field's sub-pattern against
            // `subj->field` (the promoted property keeps the field's name).
            Pattern::Struct {
                type_name, fields, ..
            } => {
                let tref = self.type_pos_ref(type_name);
                let mut tests = vec![format!("{subj} instanceof {tref}")];
                let mut binds = Vec::new();
                for fp in fields {
                    // T6b: a direct field binding takes that class field's declared kind (a generic
                    // class's with the scrutinee's type arguments substituted).
                    let k = self.struct_field_kind(type_name, &fp.field, subj_kind);
                    if let Pattern::Binding { name, .. } = &fp.pat {
                        self.declare_kind(name, k.clone());
                    }
                    let (t, b) =
                        self.classify_pattern(&fp.pat, &format!("{subj}->{}", fp.field), &k)?;
                    tests.extend(t);
                    binds.extend(b);
                }
                (tests, binds)
            }
        })
    }
}

/// Whether an emitted PHP expression is a bare variable (`$name`): reading it has no side effect, so a
/// `match` may splice it into every arm without binding it first.
fn is_plain_php_var(php: &str) -> bool {
    php.strip_prefix('$').is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}
