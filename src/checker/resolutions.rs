//! `check_resolutions` — the checked-program + rewrite-decision entry for the backend
//! pipeline (split from `mod.rs` per Invariant 13). Same contract; see `check`/`check_and_expand`.
use super::*;
use std::collections::HashSet;

/// Like [`check`], but on success also returns the `html"…"` desugarings keyed by literal
/// `Span.start` — fed to [`resolve_html`] so the backend-facing program is `Expr::Html`-free. Used
/// by the interp/VM/transpile pipeline ([`crate::cli::check_and_expand`]); plain [`check`] (e.g.
/// `phg check`) ignores the map since it never reaches a backend.
/// The checker's full resolution output — twelve side-tables the front end threads into the
/// rewriters and the VM compiler. Named so the two entry points below can share one signature
/// instead of repeating it (and drifting apart).
pub type ResolutionsOut = Result<
    (
        Vec<Diagnostic>,
        HashMap<usize, crate::ast::Expr>,
        HashMap<usize, crate::ast::Expr>,
        HashMap<usize, String>,
        Reified,
        HashMap<usize, Ty>,
        HashMap<usize, crate::ast::Expr>,
        std::collections::HashSet<usize>,
        HashMap<usize, (Option<Ty>, Option<Ty>)>,
        HashMap<usize, Vec<Ty>>,
        HashMap<usize, String>,
        // DEC-331 D9: (invoke call targets, tostring string-context targets) for `resolve_invoke_tostring`.
        (HashMap<usize, String>, HashMap<usize, String>),
        // DEC-504: named-tuple field reads — `t.bp` Member span → the field's position.
        HashMap<usize, usize>,
        // The uses whose member the checker named, for `apply_member_uses`.
        crate::checker::MemberUses,
    ),
    Vec<Diagnostic>,
>;

/// The checker's reified side-tables for the VM compiler (`compile_with`): every VM compile path threads
/// this one value (Invariant 6), so a table added here reaches all of them.
#[derive(Debug, Default, Clone)]
pub struct Reified {
    /// S2.1-broad: `Call`/`Member`/`Index` `span.start` → the concrete operand type the checker proved.
    /// Last write wins, as the VM compiler has always read it.
    pub operands: HashMap<usize, Ty>,
    /// The keys of `operands` written twice with DIFFERENT types. The transpiler reads `operands`
    /// as a fact (GENERIC-NARROW-PHP-CHECKED-ARITH), where a wrong kind picks a wrong PHP operator,
    /// so it skips these; the VM compiler's reading is unchanged.
    pub operand_conflicts: HashSet<usize>,
    /// GENERIC-PAYLOAD-OPERAND: a `match` binding's `span.start` → (its name, the payload type
    /// `check_pattern` declared it with, `T` substituted). Separate from `operands` because a
    /// synthesized binding may reuse a `Call`'s span (the `?.` UFCS receiver). Spans are unique across
    /// files and preludes (`INJECTED_SPAN_BASE`, per-file windows); a binding checked twice with two
    /// different types, or once as a non-operand (a type parameter), is recorded as `Ty::Error` (unknown).
    pub pattern_binds: HashMap<usize, (String, Ty)>,
    /// TRY-UNWRAP-OPERAND: a Result-mode `?` let-initializer's `span.start` (the `?` token) → the unwrapped
    /// `Success` type. Its own map, not `operands`: a synthesized `?` (`desugar_db`) may share its inner
    /// call's span. Same disagreement rule as `pattern_binds`.
    pub propagates: HashMap<usize, Ty>,
    /// DEC-826: how values compare at each ordering site, read by the PHP leg alone.
    pub order: super::order_bound::OrderFacts,
    /// What the keys of a map are at each site that reads or binds them, read by the PHP leg alone.
    pub keys: super::key_carry::KeyFacts,
    /// What each `Debug.dump` prints, read by the PHP leg alone.
    pub dumps: super::dump_shape::DumpFacts,
    /// What a class that extends a generic one never says, read by the PHP leg alone.
    pub heirs: super::heir_bounds::HeirFacts,
    /// A `Call`'s `span.start` -> whether its value is, or may be, the `empty` value. PHP gives such a
    /// call's result as `null`, so the transpiler puts its own value there ([`HeldEmpty`]).
    pub empties: HashMap<usize, HeldEmpty>,
    /// The `span.start` of a `?.` call whose method or function is `void`: `null` when the receiver is,
    /// else the `empty` value.
    pub safe_voids: HashSet<usize>,
    /// The function values that return nothing where a type parameter takes what they return, so PHP must
    /// be handed one that returns the `empty` value.
    pub void_callbacks: HashMap<ExprKey, VoidCallback>,
}

/// An expression by where it starts and which form it is: `f` and `f.g` start at one place.
pub type ExprKey = (usize, std::mem::Discriminant<crate::ast::Expr>);

/// Where in an argument the function value stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoidCallback {
    /// It is the argument.
    Itself,
    /// It is part of it (`List<() => T>`), where PHP cannot be handed another one.
    Inside,
}

/// What a call gives, as far as `empty` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldEmpty {
    /// Always `empty`: the call is typed `void` or `empty`.
    Always,
    /// Anything else, or visits that disagree.
    Unknown,
}

impl Checker {
    /// Declare a `match` pattern binding and record its type for the VM compiler ([`Reified`]).
    pub(super) fn declare_pattern_bind(&mut self, name: &str, ty: &Ty, span: Span) {
        if span.len > 0 {
            // A zero-length span is synthesized (`reflect`'s `synth_span`), shared by many bindings.
            let ty = if Self::is_reifiable_operand(ty) {
                ty.clone()
            } else {
                Ty::Error
            };
            let entry = (name.to_string(), ty);
            let binds = &mut self.reified_operands.pattern_binds;
            match binds.get_mut(&span.start) {
                None => {
                    binds.insert(span.start, entry);
                }
                // Never observed end to end (0 in the 3774-test `--no-capture` workspace run, 2026-11-19);
                // a duplicate key needs a defined answer, and two disagreeing types must not pick one:
                // unknown. Pinned by `pattern_bind_tests` below.
                Some(old) if *old != entry => old.1 = Ty::Error,
                Some(_) => {}
            }
        }
        self.declare(name, ty.clone(), span);
    }
}

impl Checker {
    /// Record a `Call`/`Member`/`Index` operand's proved type ([`Reified::operands`], last write
    /// wins, reifiable types only). A key visited again with another type, or visited once with a
    /// type that is not reifiable (a type parameter, `Error`), is marked in `operand_conflicts`: as
    /// with `pattern_binds`, two visits that disagree are not a fact, whichever comes first.
    pub(super) fn record_operand(&mut self, start: usize, ty: &Ty) {
        let r = &mut self.reified_operands;
        let disagrees = !Self::is_reifiable_operand(ty)
            || r.operands
                .insert(start, ty.clone())
                .is_some_and(|old| old != *ty);
        if disagrees {
            r.operand_conflicts.insert(start);
        }
    }

    /// Record a Result-mode `?` let-initializer's unwrapped type for the VM compiler ([`Reified`]).
    pub(super) fn record_propagate(&mut self, ty: &Ty, span: Span) {
        if span.len == 0 {
            return; // synthesized, possibly shared
        }
        let ty = if Self::is_reifiable_operand(ty) {
            ty.clone()
        } else {
            Ty::Error
        };
        let map = &mut self.reified_operands.propagates;
        match map.get_mut(&span.start) {
            None => {
                map.insert(span.start, ty);
            }
            Some(old) if *old != ty => *old = Ty::Error,
            Some(_) => {}
        }
    }

    /// DEC-504 / UNTYPED-DECIMAL-OPERAND: record a `var`'s inferred type for
    /// `materialize_inferred_types`, keyed by the declaration's `span.start` (the `var` token, never a
    /// lambda parameter's name token, so the shared table cannot cross the two). Only a tuple, an
    /// `int`, a `decimal` or an instance of a class, enum or interface the program declares (its type
    /// arguments as [`writable_type_arg`] allows, GENERIC-INFERRED-RECEIVER) is materialized; any
    /// other type is recorded as unknown (`Ty::Error`), so a
    /// span checked twice — a body re-checked under another context — that once yields a scalar and
    /// once something else is left un-annotated rather than mis-annotated. Same rule as
    /// [`Self::record_propagate`]: a zero-length (synthesized) span is skipped, a disagreement is unknown.
    pub(super) fn record_inferred_var(&mut self, ty: &Ty, span: Span) {
        if span.len == 0 {
            return;
        }
        let ty = match ty {
            Ty::Tuple(..) | Ty::Int | Ty::Decimal => ty.clone(),
            // GENERIC-INFERRED-RECEIVER: an instance of a class, enum or interface the program
            // declares (`var h = new Holder(1.25d)` is `Holder<decimal>`; `var b = first([new
            // Big()])` is `Big`), so its members take their operator as under the annotated
            // `Holder<decimal> h`. An argument the checker could not bind (`E` in `new
            // Success(1.25d)`) is written as an erased hole, which types nothing.
            Ty::Named(n, args)
                if (self.classes.contains_key(n)
                    || self.enums.contains_key(n)
                    || self.interfaces.contains_key(n))
                    && args.iter().all(writable_type_arg) =>
            {
                ty.clone()
            }
            _ => Ty::Error,
        };
        let map = &mut self.inferred_type_resolutions;
        match map.get_mut(&span.start) {
            None => {
                map.insert(span.start, ty);
            }
            Some(old) if *old != ty => *old = Ty::Error,
            Some(_) => {}
        }
    }
}

/// A type argument [`Checker::record_inferred_var`] may write onto a `var` (GENERIC-INFERRED-RECEIVER):
/// scalars, collections, optionals, tuples and named types over those, with type parameters and
/// unbound arguments (`Ty::Error`) as holes, which `ty_to_ast_type` writes as `Type::Erased` and the
/// backends read as untyped. `null`, a function, a union, an intersection or a fixed-size list is
/// never written.
pub(in crate::checker) fn writable_type_arg(t: &Ty) -> bool {
    match t {
        Ty::Int | Ty::Float | Ty::Decimal | Ty::Bool | Ty::String | Ty::Bytes => true,
        Ty::Param(_) | Ty::Error | Ty::Unknown => true,
        Ty::Named(_, args) => args.iter().all(writable_type_arg),
        Ty::List(e) | Ty::Set(e) | Ty::Optional(e) => writable_type_arg(e),
        Ty::Map(k, v) => writable_type_arg(k) && writable_type_arg(v),
        Ty::Tuple(ts, _) => ts.iter().all(writable_type_arg),
        Ty::Html
        | Ty::Attr
        | Ty::Void
        | Ty::Empty
        | Ty::Never
        | Ty::FixedList(..)
        | Ty::Null
        | Ty::Union(_)
        | Ty::Intersection(_)
        | Ty::Function(..) => false,
    }
}

pub fn check_resolutions(program: &Program) -> ResolutionsOut {
    check_resolutions_mode(program, false)
}

/// Like [`check_resolutions`], but in **test mode**: `test "name" { … }` items are accepted and their
/// bodies type-checked.
///
/// This exists so `phg test` can run the SAME front end as `phg check` and the LSP (DEC-252's
/// chokepoint) instead of calling the raw checker directly. It used to call `checker::check_tests`,
/// which sees no prelude injection, so every injected-prelude symbol surfaced as the user's own
/// `E-UNKNOWN-IDENT` — `phg check` accepted programs `phg test` rejected (KNOWN_ISSUES
/// §TEST-RAW-CHECKER). The only difference between the two entries is this flag; routing test mode
/// through a separate pipeline would recreate the very divergence being closed.
pub fn check_resolutions_mode(program: &Program, test_mode: bool) -> ResolutionsOut {
    let c = crate::checker::run_checker_mode(program, test_mode);
    if c.errors.is_empty() {
        // Merge the Reflect `typeName` substitutions into the call-rewrite map applied by
        // `rewrite_ufcs`. Keys are disjoint (a `typeName` site is a native member call, never UFCS);
        // ONE combined pass makes the two sugars compose when nested either way — the single walker
        // re-resolves embedded original subtrees regardless of nesting direction.
        let mut calls = c.ufcs_resolutions;
        calls.extend(c.reflect_resolutions);
        // M4/DEC-249 default-parameter fills return SEPARATELY (never merged into the rewrite_ufcs
        // map): a fill is a CHECK-TIME clone spliced back FIRST — before resolve_html/unwrap_new
        // erase nodes — or a lambda argument's already-erased nodes restore stale (the
        // db.transaction(fn) regression). `apply_default_fills` runs ahead of every other rewrite.
        // M4 as-matrix: primitive-cast → native-conversion-call substitutions, keyed by the `Cast`
        // node's span (the `as` token — disjoint from every call/UFCS/fill/reflect span). Applied by
        // the same `rewrite_ufcs` walker (its `Cast` arm now consults this map).
        calls.extend(c.cast_resolutions);
        // M-RT Slice C1: resolved overload-selector call-site rewrites join the same call-rewrite map
        // (keys are the `OverloadSelect` node spans — disjoint from every call/UFCS/fill/reflect/cast
        // span). The definition renames are returned separately (they rename items, not call sites).
        calls.extend(c.overload_resolutions);
        Ok((
            c.warnings,
            c.html_resolutions,
            calls,
            c.overload_def_renames,
            c.reified_operands,
            // DEC-239: contextual pipe-lambda param resolutions, materialized into the AST by
            // `materialize_inferred_types` (LAST in the pipeline's rewrite chain).
            c.inferred_type_resolutions,
            c.default_fills,
            // DEC-257: foreach-over-Iterator spans, lowered to while-pulls by `lower_foreach_iter`.
            c.for_iter_lowerings,
            // DEC-280: inferred foreach-binding types, written into the AST by `materialize_for_binds`.
            c.for_bind_resolutions,
            // DEC-288: inferred tuple-destructure binder types, written by `materialize_tuple_binds`.
            c.tuple_bind_resolutions,
            c.variant_resolutions, // DEC-329.3 (see field doc)
            // DEC-331 D9: the two live-node rewrite decision maps, applied by `resolve_invoke_tostring`.
            (c.invoke_call_targets, c.to_string_targets),
            // DEC-504: `t.bp` → position, rewritten to an `Index` by `rewrite_tuple_fields`
            // BEFORE `erase_tuples`, so no backend sees a named field.
            c.tuple_field_indices,
            crate::checker::MemberUses {
                names: c.private_uses,
                in_trait: c.trait_uses,
                answers: c.answers,
            },
        ))
    } else {
        Err(c.errors)
    }
}

#[cfg(test)]
mod pattern_bind_tests {
    //! The recording rule of [`Checker::declare_pattern_bind`]. No end-to-end program checks one
    //! binding twice (0 re-records in the 2026-11-19 workspace run), so the rule is pinned here.
    use super::*;

    fn record(binds: &[(&str, Ty, usize)]) -> HashMap<usize, (String, Ty)> {
        let mut c = Checker::new();
        c.push_scope();
        for (name, ty, len) in binds {
            let span = Span {
                start: 5,
                len: *len,
                line: 1,
                col: 1,
            };
            c.declare_pattern_bind(name, ty, span);
        }
        c.reified_operands.pattern_binds
    }

    #[test]
    fn a_recheck_with_the_same_type_keeps_it() {
        let got = record(&[("v", Ty::Int, 1), ("v", Ty::Int, 1)]);
        assert_eq!(got.get(&5), Some(&("v".to_string(), Ty::Int)));
    }

    #[test]
    fn a_recheck_with_another_type_records_unknown() {
        let got = record(&[("v", Ty::Int, 1), ("v", Ty::String, 1)]);
        assert_eq!(got.get(&5), Some(&("v".to_string(), Ty::Error)));
    }

    #[test]
    fn a_type_parameter_records_unknown() {
        let got = record(&[("v", Ty::Param("T".to_string()), 1)]);
        assert_eq!(got.get(&5), Some(&("v".to_string(), Ty::Error)));
    }

    #[test]
    fn an_operand_rechecked_with_another_type_is_a_conflict() {
        // The rule of [`Checker::record_operand`]: the transpiler skips a conflicting key
        // (GENERIC-NARROW-PHP-CHECKED-ARITH); the VM compiler keeps reading the last write.
        let mut c = Checker::new();
        c.record_operand(5, &Ty::Int);
        c.record_operand(5, &Ty::Int);
        c.record_operand(9, &Ty::String);
        assert!(c.reified_operands.operand_conflicts.is_empty());
        c.record_operand(5, &Ty::Float);
        assert_eq!(c.reified_operands.operand_conflicts, HashSet::from([5]));
        assert_eq!(c.reified_operands.operands.get(&5), Some(&Ty::Float));
        // A visit that proves no operand type marks the key too, before or after a reifiable one,
        // and never writes the VM's table.
        let param = Ty::Param("T".to_string());
        c.record_operand(7, &Ty::Int);
        c.record_operand(7, &param);
        c.record_operand(8, &param);
        c.record_operand(8, &Ty::Int);
        c.record_operand(11, &Ty::Error);
        assert_eq!(
            c.reified_operands.operand_conflicts,
            HashSet::from([5, 7, 8, 11])
        );
        assert_eq!(c.reified_operands.operands.get(&7), Some(&Ty::Int));
        assert_eq!(c.reified_operands.operands.get(&11), None);
    }

    #[test]
    fn a_zero_length_span_records_nothing() {
        assert!(record(&[("v", Ty::Int, 0)]).is_empty());
    }

    /// The same rule for [`Checker::record_propagate`] (TRY-UNWRAP-OPERAND).
    fn propagates(tys: &[(Ty, usize)]) -> HashMap<usize, Ty> {
        let mut c = Checker::new();
        for (ty, len) in tys {
            let span = Span {
                start: 5,
                len: *len,
                line: 1,
                col: 1,
            };
            c.record_propagate(ty, span);
        }
        c.reified_operands.propagates
    }

    #[test]
    fn a_propagate_recorded_twice_with_another_type_is_unknown() {
        assert_eq!(
            propagates(&[(Ty::Int, 1), (Ty::Int, 1)]).get(&5),
            Some(&Ty::Int)
        );
        assert_eq!(
            propagates(&[(Ty::Int, 1), (Ty::Float, 1)]).get(&5),
            Some(&Ty::Error)
        );
    }

    #[test]
    fn a_propagate_of_a_type_parameter_or_zero_length_span_is_not_an_operand() {
        let t = Ty::Param("T".to_string());
        assert_eq!(propagates(&[(t, 1)]).get(&5), Some(&Ty::Error));
        assert!(propagates(&[(Ty::Int, 0)]).is_empty());
    }

    /// The same rule for [`Checker::record_inferred_var`] (UNTYPED-DECIMAL-OPERAND): only a tuple, an
    /// `int`, a `decimal` or a declared class, enum or interface instance is kept; anything else, or
    /// a disagreement, is unknown.
    #[test]
    fn an_inferred_var_keeps_only_an_agreed_scalar_or_tuple() {
        let vars = |tys: &[(Ty, usize)]| {
            let mut c = Checker::new();
            for (ty, len) in tys {
                let (start, line, col) = (5, 1, 1);
                c.record_inferred_var(
                    ty,
                    Span {
                        start,
                        len: *len,
                        line,
                        col,
                    },
                );
            }
            c.inferred_type_resolutions.get(&5).cloned()
        };
        assert_eq!(
            vars(&[(Ty::Decimal, 1), (Ty::Decimal, 1)]),
            Some(Ty::Decimal)
        );
        assert_eq!(vars(&[(Ty::Int, 1)]), Some(Ty::Int));
        let tup = Ty::Tuple(vec![Ty::Int, Ty::String], None);
        assert_eq!(vars(&[(tup.clone(), 1)]), Some(tup));
        assert_eq!(vars(&[(Ty::String, 1)]), Some(Ty::Error));
        assert_eq!(vars(&[(Ty::Int, 1), (Ty::String, 1)]), Some(Ty::Error));
        assert_eq!(vars(&[(Ty::Int, 1), (Ty::Decimal, 1)]), Some(Ty::Error));
        assert_eq!(vars(&[(Ty::String, 1), (Ty::Int, 1)]), Some(Ty::Error));
        assert_eq!(vars(&[(Ty::Int, 0)]), None);
        // GENERIC-INFERRED-RECEIVER: a named generic type is kept only when the program declares it.
        let undeclared = Ty::Named("Holder".into(), vec![Ty::Decimal]);
        assert_eq!(vars(&[(undeclared, 1)]), Some(Ty::Error));
    }

    /// GENERIC-INFERRED-RECEIVER: the type arguments written onto an inferred `var`.
    #[test]
    fn a_type_argument_is_written_only_when_built_from_writable_parts() {
        let named = |args| Ty::Named("Box".into(), args);
        for t in [
            Ty::Int,
            Ty::Decimal,
            Ty::String,
            Ty::List(Box::new(Ty::Decimal)),
            Ty::Map(Box::new(Ty::String), Box::new(Ty::Int)),
            Ty::Optional(Box::new(Ty::Float)),
            Ty::Tuple(vec![Ty::Int, Ty::Bool], None),
            named(vec![named(vec![Ty::Decimal])]),
            Ty::Param("T".into()),
            Ty::Error,
            named(vec![Ty::Decimal, Ty::Error]),
            Ty::List(Box::new(Ty::Param("T".into()))),
        ] {
            assert!(writable_type_arg(&t), "{t:?} is written");
        }
        for t in [
            Ty::Null,
            Ty::Map(Box::new(Ty::String), Box::new(Ty::Null)),
            Ty::Tuple(vec![Ty::Int, Ty::Union(vec![Ty::Int, Ty::String])], None),
            named(vec![Ty::Function(vec![], Box::new(Ty::Int), vec![])]),
            Ty::FixedList(Box::new(Ty::Int), 2),
        ] {
            assert!(!writable_type_arg(&t), "{t:?} is not written");
        }
    }
}
