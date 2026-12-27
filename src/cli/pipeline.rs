//! The front-end pipeline chokepoints (`check_and_expand` / reified variants — Invariants
//! 5+6) and the `cmd_*` entry points every backend rides through.

use super::ladder::reject_native_only_transpile;
use super::*;

/// Run a pipeline closure on a worker thread with a large (256 MB) stack. The tokenizer is iterative,
/// but the parser, checker, compiler, and tree-walking interpreter all recurse on the native stack
/// in proportion to expression/call nesting. A generous, *known* stack makes the explicit depth
/// limits (`limits::MAX_NEST_DEPTH`, `limits::MAX_CALL_DEPTH`) — not Rust's ambient frame budget —
/// the thing that bounds recursion, so adversarial-but-bounded input faults cleanly instead of
/// aborting, identically whether called from the CLI's main thread or a 2 MB test thread.
pub(super) fn on_deep_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(crate::limits::DEEP_STACK_BYTES)
            .spawn_scoped(s, f)
            .expect("spawn pipeline worker thread")
            .join()
            // The worker already printed its panic; pass it on instead of adding a second one.
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// [`on_deep_stack`] for the `phg` binary's `main`.
pub fn with_deep_stack(f: impl FnOnce() + Send) {
    on_deep_stack(f);
}

/// lex + parse, rendering the stage error to a single line. Every stage now returns a unified
/// [`crate::diagnostic::Diagnostic`] that renders itself (stage prefix + position), so the CLI
/// just calls `to_string()` rather than hand-formatting per stage.
pub(super) fn lex_parse(src: &str) -> Result<Program, String> {
    let tokens = lex(src).map_err(|e| e.render(src))?;
    Parser::new(tokens)
        .parse_program()
        .map_err(|e| e.render(src))
}

/// Public lex + parse of a single source string into an **unchecked** `Program` (no type-check, no
/// alias/generic expansion). Exposes the private [`lex_parse`] for callers that want to run the
/// type-checker themselves and surface its diagnostics without aborting — e.g. the WASM playground,
/// which feeds the parsed program to [`check_json_program`] to render errors *and* warnings rather
/// than the fatal first-error string [`parse_checked`] produces. A syntax error still returns `Err`.
pub fn parse_program(src: &str) -> Result<Program, String> {
    lex_parse(src)
}

/// Render a pre-check pass's diagnostics into the pipeline's one-per-line error string.
fn render_all(ds: &[crate::diagnostic::Diagnostic], diag_src: &str) -> String {
    crate::diagnostic::Diagnostic::render_all(ds, diag_src, "error").join("\n")
}

pub fn check_and_expand(prog: &Program, diag_src: &str) -> Result<Program, String> {
    check_and_expand_reified(prog, diag_src).map(|(p, _)| p)
}

/// Like [`check_and_expand`], but also returns the checker's **reified-operand side-table** (S2.1-broad):
/// `expr span.start -> resolved Ty` for `Call`/`Member`/`Index` results, fed to the VM compiler
/// ([`crate::compiler::compile_with`]) so a generic method result / field read specializes as the
/// arithmetic operand the checker proved. The interpreter paths use the map-dropping wrapper above.
#[allow(clippy::type_complexity)]
pub fn check_and_expand_reified(
    prog: &Program,
    diag_src: &str,
) -> Result<(Program, crate::checker::Reified), String> {
    check_and_expand_reified_mode(prog, diag_src, false)
}

/// `phg test`'s front end: [`check_and_expand`] with `test` items accepted.
///
/// It exists so the runner shares THIS pipeline instead of calling the raw checker. `phg test` used
/// to call `checker::check_tests` directly, which sees no prelude injection, no intrinsic/variant
/// import resolution and no DI/Db desugar — so every symbol that lives only in an injected prelude
/// came back as the user's own `E-UNKNOWN-IDENT`, and a program `phg check` accepted could not be
/// tested at all (KNOWN_ISSUES §TEST-RAW-CHECKER). That is the hole DEC-252 closed for the LSP and
/// left open here.
///
/// The ONLY difference from the normal path is the test-mode flag threaded into the checker. Giving
/// test mode its own pipeline would recreate exactly the divergence this closes, so it must stay a
/// flag through the shared body below.
///
/// `phg check` ≡ LSP ≡ `phg test` holds since DEC-486 (2026-09-02): `phg check` / `check --json` use
/// [`check_and_expand_for_check`] and the LSP [`front_end_diagnostics`], both of which derive the flag
/// from the document ([`crate::ast::has_test_items`]) — the same shared body, the same flag. An earlier
/// version of this comment claimed the equivalence before it held; a milestone panel disproved it, and
/// the item-desugar gap it also named is CLOSED (CD-31: nine item walks carry explicit `Item::Test` arms).
pub fn check_and_expand_tests(prog: &Program, diag_src: &str) -> Result<Program, String> {
    check_and_expand_reified_mode(prog, diag_src, true).map(|(p, _)| p)
}

/// `phg check`'s front end (DEC-486): [`check_and_expand`] in TEST MODE when the document declares a
/// `test` item, the strict mode otherwise. ONLY `check`/`check --json` and the LSP derive the mode
/// from the document — `run`/`transpile`/`build` ([`check_and_expand`]) and the bundle gate
/// ([`cmd_check`]) stay strict, so production code cannot smuggle a test block into a release.
pub fn check_and_expand_for_check(prog: &Program, diag_src: &str) -> Result<Program, String> {
    let test_mode = crate::ast::has_test_items(prog);
    check_and_expand_reified_mode(prog, diag_src, test_mode).map(|(p, _)| p)
}

fn check_and_expand_reified_mode(
    prog: &Program,
    diag_src: &str,
    test_mode: bool,
) -> Result<(Program, crate::checker::Reified), String> {
    // DEC-239: expand the pipe operator out of the AST FIRST — before any other pass walks
    // expressions — so `Expr::Pipe`/`Expr::PipePlaceholder` exist only for the formatter and no
    // desugar/checker/backend ever sees them. Infallible (placeholder shape is parse-validated).
    let prog = &crate::checker::lower_pipes(prog.clone());
    // Import-redesign S2 stage C: enforce injected-type import discipline on the RAW user program,
    // BEFORE any prelude injection or the S1 qualifier collapse — so the preludes' own bare internals
    // are never scanned and bare-vs-qualified is still distinguishable. A bare injected member type
    // (`Router`, `Duration`, …) or `#[Route]` used without a member-import is `E-INJECTED-TYPE-BARE`.
    let injected_violations = crate::checker::enforce_injected_discipline(prog);
    if !injected_violations.is_empty() {
        return Err(render_all(&injected_violations, diag_src));
    }
    // DEC-196 Q3: fault-intrinsic import discipline (`Core.Assert`/`Core.Abort`). On the RAW program
    // (bare-vs-qualified still distinguishable): validate that every intrinsic call is covered by the
    // matching import (`E-UNIMPORTED` otherwise) AND normalize the qualified form `Assert.assert(x)`
    // down to the bare intrinsic `assert(x)` every backend already lowers. A no-op unless an intrinsic
    // module is touched, so intrinsic-free programs are byte-for-byte unchanged.
    let intrinsic_rewritten = match crate::checker::resolve_intrinsic_imports(prog.clone()) {
        Ok(p) => p,
        Err(ds) => {
            return Err(render_all(&ds, diag_src));
        }
    };
    let prog = &intrinsic_rewritten;
    // Feature-availability gate: an import of a Core module whose natives are compiled out of THIS
    // build (e.g. `Core.Database` under `--no-default-features`) is ONE clean `E-EXTENSION-DISABLED` — never
    // the wall of prelude-internal `E-UNKNOWN-IDENT`s the injection below would otherwise produce.
    if let Some(d) = super::preludes::unavailable_core_module(prog) {
        return Err(d.render(diag_src));
    }
    // UA-L2 (registry-unification): one fold over `CORE_MODULES` replaces the former eight chained
    // `inject_*_prelude` calls — a no-op for programs that import no injected Core module. Byte-identical
    // to the old chain (proven over the whole corpus at cutover); adding a Core module is now one row.
    let injected = inject_core_modules(prog);
    // DEC-686 (a): a user type named like an injected type is ONE `E-DUP-TYPE` at its declaration,
    // before the checker could cascade into the prelude's lines.
    let clashes = super::injected_clash::injected_type_clashes(&injected);
    if !clashes.is_empty() {
        return Err(render_all(&clashes, diag_src));
    }
    // The passes below list what a class inherits, so its size is judged before them.
    if let Some(e) = crate::checker::copy_limits::inheritance_error(&injected) {
        return Err(e.render(diag_src));
    }
    // M6 W2: lower `Http.autoRouter()` into explicit `Router` construction from the `#[Route]`-
    // annotated handlers — BEFORE the checker, so the generated registration type-checks like
    // hand-written code (a no-op unless `Core.Http` is imported). The `#[Route]` attrs survive for the
    // checker's validation pass, then are inert for the backends.
    let routed = crate::checker::desugar_auto_router(injected.into_owned());
    // Import-redesign S1: collapse qualified injected-type references (`Http.Router`, `Time.Duration`,
    // `Decimal.RoundingMode`) in type-annotation position down to their bare injected type — so both the
    // checker AND every backend see the plain `Router`/`Duration`/`RoundingMode` the preludes declare.
    // Runs after `desugar_auto_router` (its generated `Router` construction is bare already) and before
    // `check_resolutions`.
    let routed = crate::checker::collapse_injected_type_qualifiers(routed);
    // Wave B B-2c (DEC-186): resolve imported injected-enum variants (`import Core.Result.Success;` /
    // `… as X;` / grouped) to their qualified `Enum.Variant` form, so the proven qualified construction +
    // pattern paths handle them byte-identically. A no-op unless a variant import is present. Runs after
    // the qualifier collapse (its output is bare injected TYPE names, disjoint from variant heads) and
    // before `check_resolutions`.
    let routed = crate::checker::resolve_variant_imports(routed);
    // DI v1: expand `inject<T>()` composition roots into plain `new` construction (a synthesized
    // `__phorj_di_<T>()` factory per type). Pre-check, so the graph type-checks like hand-written
    // code (Inv-5); E-DI-*/E-INJECT-NO-TYPE surface here like the other pre-check passes.
    let routed = crate::checker::desugar_di(routed).map_err(|ds| render_all(&ds, diag_src))?;
    // DEC-208 S2: lower the type-directed `Core.Database` hydration calls (`queryInto` family)
    // into plain construction via synthesized per-class helpers (row class from the sink type OR a
    // call-site turbofish, which wins; arity checked, `E-TYPE-ARG-COUNT`). Pre-check (Inv-5) — the
    // generated `new T(row.getX(..)?)` graph type-checks like hand-written code on both backends.
    let routed = crate::checker::desugar_db(routed).map_err(|ds| render_all(&ds, diag_src))?;
    // DEC-318: `#[Config]` typed-config injection — `#[Entry] main(config: T)` becomes a zero-arg
    // entry whose body opens with `T config = <provider>();`. Pre-check, so the injected call
    // type-checks like hand-written code and every backend (and the PHP output) runs the one
    // desugared AST (Inv-5 — pure, so it stays INSIDE the byte-identity spine).
    let routed = crate::checker::desugar_config(routed).map_err(|ds| render_all(&ds, diag_src))?;
    // DEC-760: the readers and writers behind `Json.decode<T>` / `Json.encode`, added as functions of the
    // program (a no-op unless it calls one), so they are checked and lowered like the rest.
    let routed = super::json_codec::expand_json_codecs(routed, test_mode);
    // DEC-818/DEC-827: a private name another declaration of the object uses gets its own internal name.
    let routed = crate::checker::split_private_names(routed);
    let prog = &routed;
    match crate::checker::check_resolutions_mode(prog, test_mode) {
        Ok((
            warnings,
            html,
            ufcs,
            overload_renames,
            reified,
            pipe_params,
            fills,
            for_iters,
            for_binds,
            tuple_binds,
            // DEC-329.3: span.start → owning enum, consumed by `qualify_variants` below.
            variant_enums,
            // DEC-331 D9: (invoke-call targets, tostring string-context targets) for the outermost pass.
            invoke_tostring,
            // DEC-504: `t.bp` Member span → field position, consumed by `rewrite_tuple_fields`.
            tuple_fields,
            member_uses,
        )) => {
            // DEC-417: was "warning: type error at …"
            for w in crate::diagnostic::Diagnostic::render_all(&warnings, diag_src, "warning") {
                eprintln!("{w}");
            }
            // Row 4j1: a UFCS replacement is a CHECK-TIME clone spliced after `resolve_html` has run
            // over the main tree, so it gets the same resolution first — a throws-mode `?` in a
            // relocated receiver (`(f()?).length()`) otherwise reached every backend unerased.
            let ufcs_resolved: std::collections::HashMap<usize, crate::ast::Expr> = ufcs
                .into_iter()
                .map(|(k, v)| (k, crate::checker::resolve_html_expr(v, &html)))
                .collect();
            // De-alias types, erase `html"…"` literals into their `Html.concat([…])` kernel calls
            // (built by the checker, keyed by span), then erase generic type parameters — all three
            // are front-end sugar removed before any backend runs (M-RT S7 adds the last).
            // Feature C: `unwrap_new` strips the `Expr::New` construction wrapper after the type sugar
            // is gone, so every backend sees the plain construction `Call`. Slice 6: `rewrite_ufcs`
            // runs last, rewriting each resolved `x.f(a)` member call into the ordinary free/native
            // call `f(x, a)` the checker chose — by then the receiver/args are fully de-sugared.
            // Batch D: inject `= null` defaults for optional instance fields (after aliases are
            // expanded, so an aliased optional is already `Type::Optional`) — a front-end desugar so
            // every backend initializes them identically.
            // Slice C1: rename each return-overload member's *definition* to its mangled name (by decl
            // span); the resolved selector *call sites* were already merged into `ufcs` above and are
            // rewritten to the same mangled names by `rewrite_ufcs`. A no-op when no function is
            // return-overloaded (so single-overload programs stay byte-identical).
            // B1b: inline `parent.constructor(…)` LAST, so the cloned parent body is already fully
            // de-sugared (aliases/html/generics/new/UFCS/overload-renames all applied). A no-op unless
            // a constructor forwards to its parent — programs without it stay byte-identical.
            // DEC-239: `materialize_inferred_types` runs LAST — after `rewrite_ufcs` has spliced any
            // recorded replacement subtrees back in — writing each checker-inferred contextual
            // pipe-lambda param type into the AST (`Type::Infer` → concrete), so the VM compiler's
            // `resolve_cty` and the transpiler's kind analysis specialize exactly as the checker
            // proved (Invariant 7). In-place `Param.ty` mutation only — no cloned-subtree staleness.
            // M4/DEC-249: default fills splice FIRST — they are check-time clones of still-sugared
            // source, so every later pass (aliases/html/generics/new/UFCS) must process the spliced
            // subtrees exactly like hand-written code (see `rewrite_fills`).
            // DEC-257: foreach-over-Iterator lowers LAST of all — a statement-level rewrite,
            // independent of every expression rewrite above; its generated hasNext/next pulls
            // are plain method calls needing no further pass on any backend.
            Ok((
                // DEC-331 D9: `resolve_invoke_tostring` runs OUTERMOST (after every other rewrite) on
                // the final LIVE nodes — `x(args)`→`x.<invoke>(args)`, string-context object→`<x>.<toStr>()`
                // (see the pass; live-node timing sidesteps the default-fill staleness that keeps it out
                // of the check-time rewrite maps).
                crate::checker::resolve_invoke_tostring(
                // DEC-329.3: `qualify_variants` runs OUTERMOST (splice-back passes keep source
                // spans), rewriting every variant use to its canonical enum-qualified form.
                crate::checker::qualify_variants(
                // DEC-288: write inferred tuple-destructure binder types into the AST (Invariant 7),
                // then erase tuple literals to list literals LAST (both independent rewrites), so no
                // backend sees `Expr::Tuple` and every tuple binder carries its concrete type.
                // DEC-504: resolve named-tuple field reads (`t.bp` -> `t[1]`) IMMEDIATELY inside the
                // erasure — the rewrite must see `Expr::Tuple` receivers still intact, and every
                // backend must see only the index read that survives it.
                crate::checker::erase_tuples(crate::checker::rewrite_tuple_fields(
                    crate::checker::materialize_tuple_binds(
                    crate::checker::lower_foreach_iter(
                    // DEC-280 / Invariant 7: inferred foreach-binding types written into the AST
                    // (after erasure, before the Iterator lowering consumes the For's `ty`).
                    crate::checker::materialize_for_binds(
                        crate::checker::materialize_inferred_types(
                            // DEC-643: a compound place's parts bound once, typed by the pass above.
                            crate::checker::lower_compound_assigns(
                            crate::checker::inline_parent_ctors(
                                crate::checker::apply_member_uses(
                                crate::checker::rename_overload_defs(
                                    crate::checker::rewrite_ufcs(
                                        crate::checker::unwrap_new(crate::checker::erase_generics(
                                            crate::checker::resolve_html(
                                                crate::checker::inject_optional_field_defaults(
                                                    crate::checker::expand_aliases(
                                                        // DEC-298: rewrite variadic params `T ...name`
                                                        // → `List<T> name` before aliases/generics, so
                                                        // every backend sees a plain List param.
                                                        &crate::checker::desugar_variadic_params(
                                                            crate::checker::apply_default_fills(
                                                                prog.clone(),
                                                                &fills,
                                                            ),
                                                        ),
                                                    ),
                                                ),
                                                &html,
                                            ),
                                        )),
                                        &ufcs_resolved,
                                    ),
                                    &overload_renames,
                                ),
                                &member_uses,
                                ),
                            ), &pipe_params),
                            &pipe_params,
                        ),
                        &for_binds,
                    ),
                        &for_iters,
                    ),
                    &tuple_binds,
                    ),
                    &tuple_fields,
                )),
                &variant_enums,
                ),
                &invoke_tostring.0,
                &invoke_tostring.1,
                ),
                reified,
            ))
        }
        Err(errs) => Err(render_all(&errs, diag_src)),
    }
}

/// The STRUCTURED front-end diagnostics for a parsed program — the SAME injection + desugar + check
/// sequence [`check_and_expand_reified`] runs, but returning structured [`crate::diagnostic::Diagnostic`]s
/// (the first failing pass's errors; else the checker's warnings) instead of rendered strings.
///
/// DEC-252 (check ≡ LSP): the LSP diagnostics path MUST route through this, so an injected-type program
/// (`import Core.Secret;`, `Core.Database`, `Core.Json`, …) is checked against the SAME prelude-injected world
/// `phg check` sees — never the spurious `E-UNKNOWN-IDENT` wall the raw checker emits on the un-injected
/// program. **STANDING RULE:** this mirrors `check_and_expand_reified`'s pass sequence exactly; any change
/// to that sequence must be reflected here. Drift is guarded by `front_end_diagnostics_agrees_with_check`
/// (tests below), which asserts the two agree on error-presence across injected/clean/error programs — so
/// a diagnostic-emitting pass added to one but not the other fails the suite.
pub fn front_end_diagnostics(prog: &Program) -> Vec<crate::diagnostic::Diagnostic> {
    front_end_diagnostics_result(prog).unwrap_or_else(|errs| errs)
}

/// [`front_end_diagnostics`] with the verdict kept: `Ok(warnings)` when the program checks,
/// `Err(errors)` otherwise. `check --json` needs the split (its exit code is the verdict); the LSP
/// flattens it. DEC-486: the checker runs in test mode when the document declares a `test` item.
pub fn front_end_diagnostics_result(
    prog: &Program,
) -> Result<Vec<crate::diagnostic::Diagnostic>, Vec<crate::diagnostic::Diagnostic>> {
    let test_mode = crate::ast::has_test_items(prog);
    // DEC-239: mirror of `check_and_expand_reified` — pipes lower FIRST here too.
    let prog = &crate::checker::lower_pipes(prog.clone());
    let injected_violations = crate::checker::enforce_injected_discipline(prog);
    if !injected_violations.is_empty() {
        return Err(injected_violations);
    }
    let prog = crate::checker::resolve_intrinsic_imports(prog.clone())?;
    if let Some(d) = super::preludes::unavailable_core_module(&prog) {
        return Err(vec![d]);
    }
    let injected = inject_core_modules(&prog);
    // DEC-686 (a): mirrored from `check_and_expand_reified` (DEC-252 drift rule).
    let clashes = super::injected_clash::injected_type_clashes(&injected);
    if !clashes.is_empty() {
        return Err(clashes);
    }
    if let Some(e) = crate::checker::copy_limits::inheritance_error(&injected) {
        return Err(vec![e]);
    }
    let routed = crate::checker::desugar_auto_router(injected.into_owned());
    let routed = crate::checker::collapse_injected_type_qualifiers(routed);
    let routed = crate::checker::resolve_variant_imports(routed);
    let routed = crate::checker::desugar_di(routed)?;
    let routed = crate::checker::desugar_db(routed)?;
    // DEC-318 `#[Config]` injection — mirrored from `check_and_expand_reified` (DEC-252 drift rule).
    let routed = crate::checker::desugar_config(routed)?;
    let routed = super::json_codec::expand_json_codecs(routed, test_mode); // DEC-760, mirrored too
    match crate::checker::check_resolutions_mode(&routed, test_mode) {
        Ok((warnings, ..)) => Ok(warnings),
        Err(errs) => Err(errs),
    }
}

/// lex + parse + type-check (the gate). Renders every type error, one per line.
pub(super) fn parse_checked(src: &str) -> Result<Program, String> {
    let prog = lex_parse(src)?;
    check_and_expand(&prog, src)
}

/// Like [`parse_checked`], but also returns the checker's **reified-operand side-table** so a
/// VM-running caller can [`compile_with`] it — the byte-identical path [`cmd_run`] uses. Without it,
/// a method-call/field-read result used as an arithmetic operand (`a.join() + b.join()`,
/// `box.get() + 1`) is rejected by the VM compiler (`ctype` falls through to `method_rets`) while the
/// interpreter accepts it — a `engine divergence` divergence. Any inline-source path that builds a
/// `BytecodeProgram` (`disasm`, `bench`) MUST use this, not `parse_checked` + `compile`.
#[allow(clippy::type_complexity)]
pub(super) fn parse_checked_reified(
    src: &str,
) -> Result<(Program, crate::checker::Reified), String> {
    let prog = lex_parse(src)?;
    check_and_expand_reified(&prog, src)
}

/// Public lex + parse + check of a single source string into a checked, alias-expanded `Program`.
/// Exposes the private [`parse_checked`] pipeline for callers that need a ready-to-run program from
/// inline source — e.g. `tests/serve.rs`, which builds a serve program then drives it through
/// [`crate::serve::serve`] over an in-memory transport.
pub fn parse_checked_program(src: &str) -> Result<Program, String> {
    parse_checked(src)
}

/// Like [`parse_checked_program`], but also returns the reified-operand side-table — so a caller (e.g.
/// `tests/serve.rs`) can build the VM serve factory ([`crate::serve::web_vm_factory`]) on the exact
/// byte-identical path the CLI uses.
#[allow(clippy::type_complexity)]
pub fn parse_checked_program_reified(
    src: &str,
) -> Result<(Program, crate::checker::Reified), String> {
    parse_checked_reified(src)
}

/// `run`: lex -> parse -> check (gate) -> interpret -> captured stdout.
/// M8.5 interop: refuse to *execute* a program that uses foreign `declare` symbols. The Rust backends
/// (interpreter/VM) have no PHP runtime, so a foreign call cannot run — the program is PHP-target-only.
/// `check`/`transpile` work fully; only interp/VM hit this one clean pre-flight gate (no per-call
/// fault machinery in the execution paths). A single scan after type-checking, before any backend.
pub fn foreign_runtime_gate(prog: &Program) -> Result<(), String> {
    use crate::ast::Item;
    let has_foreign = prog.items.iter().any(|it| {
        matches!(it, Item::Function(f) if f.foreign) || matches!(it, Item::Class(c) if c.foreign)
    });
    if has_foreign {
        return Err(
            "error[E-FOREIGN-RUNTIME]: this program declares foreign PHP symbols (`declare`), \
             which require the PHP runtime to execute. The Rust backends (both engines) have no PHP \
             runtime — transpile it instead: `phg transpile <file> > out.php && php out.php`.\n"
                .to_string(),
        );
    }
    Ok(())
}

/// Check + de-sugar a program for the interactive debugger (M-DX S5): the same `check_and_expand`
/// the run backends use, plus the foreign-runtime gate (the debugger is interpreter-only, so a
/// `declare`d foreign-PHP program can't be stepped). Shared by the REPL and DAP frontends.
pub fn check_and_expand_for_debug(prog: &Program, diag_src: &str) -> Result<Program, String> {
    let checked = check_and_expand(prog, diag_src)?;
    foreign_runtime_gate(&checked)?;
    Ok(checked)
}

/// The S3.4 role guard for every `phg run` path (DEC-331 D6): refuse a program that declares only a
/// `Web` entry before the checker runs, naming the verb that would have worked.
///
/// **Why this is called at each run entry point rather than at one chokepoint.** The nine run paths
/// (string/`Unit` × plain/`_exit` × interp/VM, plus the two `cmd_*_exit`) share no single step before
/// the checker: `cmd_treewalk` parses-and-checks in one call, `cmd_run` parses then checks, and the
/// `Unit` paths arrive already parsed. The obvious chokepoints — `parse_checked`,
/// `check_and_expand{,_reified}` — are shared with `check`, `transpile` and `benchmark`, where a
/// web-only program is perfectly legal and must NOT be refused. Guarding at the verb boundary is what
/// keeps the refusal scoped to running.
///
/// The guard runs BEFORE the check (plan §3, ruled 2026-08-28): a program that is both role-mismatched
/// and type-broken reports the mismatch, because the verb is wrong regardless of the type errors and
/// the user was not trying to run this program at all.
pub(super) fn run_guard(prog: &Program) -> Result<(), String> {
    crate::cli::role_mismatch::guard(prog, crate::ast::EntryRole::Cli)
}

/// [`parse_checked`] for the run verbs: parse, apply [`run_guard`], then check.
pub(super) fn parse_checked_for_run(src: &str) -> Result<Program, String> {
    let prog = lex_parse(src)?;
    run_guard(&prog)?;
    check_and_expand(&prog, src)
}

pub fn cmd_treewalk(src: &str) -> Result<String, String> {
    crate::native::log::reset_channels();
    on_deep_stack(|| {
        let prog = parse_checked_for_run(src)?;
        foreign_runtime_gate(&prog)?;
        // S4.3 cutover: a program that uses `spawn` runs on the cooperative green-thread driver (real
        // task interleaving); every other program stays on the unchanged synchronous interpreter. wasm
        // (and a `--no-default-features` build without `green`) keeps the eager path — the cfg gate
        // makes the cooperative driver absent there. Byte-identical to the VM leg via the shared scheduler.
        #[cfg(all(feature = "green", not(target_arch = "wasm32")))]
        if crate::ast::uses_concurrency(&prog) {
            return crate::interpreter::run_cooperative_interp(&prog)
                .map(|(out, _exit)| out)
                .map_err(|f| f.diag.to_string());
        }
        interpret(&prog).map_err(|e| e.to_string())
    })
}

/// The VM leg (`phg run`'s default engine): lex -> parse -> check (gate) -> compile -> VM -> captured stdout.
/// The bytecode backend; must produce byte-identical output to `cmd_treewalk` (differential).
/// Build a `Vm` for `program`, attaching a fresh JIT hot-function cache when the `jit` feature is on
/// (b3b — wire `phg run` to the JIT). A fresh cache per program run keeps the compile-once cache
/// correctly scoped to the one program's bytecode. On a non-jit build this is exactly `Vm::new`.
pub(super) fn vm_for(program: &BytecodeProgram) -> Vm<'_> {
    #[cfg(feature = "jit")]
    {
        // JIT by default; `phg run --no-jit` (crate::vm::set_jit_enabled(false)) falls back to the
        // pure VM without a rebuild — the byte-identical oracle path, an escape hatch for a suspected
        // JIT issue.
        if crate::vm::jit_enabled() {
            Vm::new(program).with_jit(std::rc::Rc::new(std::cell::RefCell::new(
                crate::vm::JitCache::new(),
            )))
        } else {
            Vm::new(program)
        }
    }
    #[cfg(not(feature = "jit"))]
    {
        Vm::new(program)
    }
}

pub fn cmd_run(src: &str) -> Result<String, String> {
    crate::native::log::reset_channels();
    on_deep_stack(|| {
        let parsed = lex_parse(src)?;
        run_guard(&parsed)?;
        let (prog, reified) = check_and_expand_reified(&parsed, src)?;
        foreign_runtime_gate(&prog)?;
        let program = compile_with(&prog, &reified).map_err(|e| e.to_string())?;
        #[cfg(all(feature = "green", not(target_arch = "wasm32")))]
        if crate::ast::uses_concurrency(&prog) {
            return crate::vm::run_cooperative_vm(&program)
                .map(|(out, _exit)| out)
                .map_err(|f| f.diag.to_string());
        }
        vm_for(&program).run().map_err(|e| e.to_string())
    })
}

/// `check`: lex -> parse -> check; report success or the type errors.
pub fn cmd_check(src: &str) -> Result<String, String> {
    on_deep_stack(|| {
        parse_checked(src)?;
        Ok("OK (type-checks clean)\n".to_string())
    })
}

// --- Program-taking runners (M5 S2b) -----------------------------------------------------------
// The project loader (`crate::loader`) resolves a file path to a single, possibly multi-file-merged
// `Program`; these run/check/transpile it. They mirror the `cmd_*(&str)` pipelines exactly (same
// check -> de-alias -> backend), so a loose single-file program routed through `loader` produces
// byte-identical output. `diag_src` carries the source for error carets (`""` for a merged unit).

/// `run` on a loaded [`Unit`] (interpreter backend). A runtime fault is rendered **with its stack
/// trace** (error-handling slice 1): frames are attributed to files via the unit's `fn_files`, and the
/// caret is drawn against the innermost frame's source (project mode) or the single `diag_src` (loose).
pub fn treewalk_program(unit: &crate::loader::Unit) -> Result<String, String> {
    on_deep_stack(|| {
        run_guard(&unit.program)?;
        let checked = check_and_expand(&unit.program, &unit.diag_src)?;
        foreign_runtime_gate(&checked)?;
        #[cfg(all(feature = "green", not(target_arch = "wasm32")))]
        if crate::ast::uses_concurrency(&checked) {
            return crate::interpreter::run_cooperative_interp(&checked)
                .map(|(out, _exit)| out)
                .map_err(|f| {
                    let mut e = f.diag;
                    let src = unit.attribute_frames(&mut e);
                    e.render(&src)
                });
        }
        interpret(&checked).map_err(|mut e| {
            let src = unit.attribute_frames(&mut e);
            e.render(&src)
        })
    })
}

/// The VM leg on a loaded [`Unit`] (bytecode + VM backend). Same trace rendering as [`treewalk_program`].
pub fn run_program(unit: &crate::loader::Unit) -> Result<String, String> {
    on_deep_stack(|| {
        run_guard(&unit.program)?;
        let (checked, reified) = check_and_expand_reified(&unit.program, &unit.diag_src)?;
        foreign_runtime_gate(&checked)?;
        let program = compile_with(&checked, &reified).map_err(|e| e.to_string())?;
        #[cfg(all(feature = "green", not(target_arch = "wasm32")))]
        if crate::ast::uses_concurrency(&checked) {
            return crate::vm::run_cooperative_vm(&program)
                .map(|(out, _exit)| out)
                .map_err(|f| {
                    let mut e = f.diag;
                    let src = unit.attribute_frames(&mut e);
                    e.render(&src)
                });
        }
        vm_for(&program).run().map_err(|mut e| {
            let src = unit.attribute_frames(&mut e);
            e.render(&src)
        })
    })
}

/// `check` on an already-loaded program — in test mode when it declares a `test` item (DEC-486).
pub fn check_program(prog: &Program, diag_src: &str) -> Result<String, String> {
    on_deep_stack(|| {
        check_and_expand_for_check(prog, diag_src)?;
        Ok("OK (type-checks clean)\n".to_string())
    })
}

/// `check --json` on an already-loaded program: machine-readable diagnostics for editor / LSP
/// integration (the seam `diagnostic.rs` calls out). Returns the JSON array (errors then warnings; see
/// [`crate::diagnostic::diagnostics_json`]) and whether any *error* was present, so the caller prints
/// the array to **stdout** and exits 0 (clean / warnings only) or 1 (errors) — `check`'s exit
/// semantics, but the array is always the output and nothing goes to stderr. Positions ride on each
/// diagnostic, so no `diag_src` is needed. Routes through the SAME shared front end as `phg check` and
/// the LSP (DEC-486) — it used to call the raw checker, so an injected-prelude program `phg check`
/// accepted came back as `unknown function \`Secret\`` here [reproduced 2026-09-02].
pub fn check_json_program(prog: &Program) -> (String, bool) {
    on_deep_stack(|| match front_end_diagnostics_result(prog) {
        Ok(warnings) => (crate::diagnostic::diagnostics_json(&[], &warnings), false),
        Err(errs) => (crate::diagnostic::diagnostics_json(&errs, &[]), true),
    })
}

/// [`check_json_program`] on a loaded [`Unit`](crate::loader::Unit), with the warnings its source text
/// gives ([`crate::loader::Unit::source_warnings`]) after the checker's.
pub fn check_json_unit(unit: &crate::loader::Unit) -> (String, bool) {
    let text: Vec<_> = unit
        .source_warnings()
        .into_iter()
        .flat_map(|(_, _, found)| found)
        .collect();
    on_deep_stack(|| match front_end_diagnostics_result(&unit.program) {
        Ok(mut warnings) => {
            warnings.extend(text);
            (crate::diagnostic::diagnostics_json(&[], &warnings), false)
        }
        Err(errs) => (crate::diagnostic::diagnostics_json(&errs, &text), true),
    })
}

/// Print the warnings a loaded unit's source text gives to stderr, each under its file's path.
pub fn print_source_warnings(unit: &crate::loader::Unit) {
    for (path, src, found) in unit.source_warnings() {
        let at = path.map_or(String::new(), |p| {
            format!("{}: ", crate::diagnostic::one_line(p.display()))
        });
        for w in crate::diagnostic::Diagnostic::render_all(&found, src, "warning") {
            eprintln!("{at}{w}");
        }
    }
}

/// `transpile` on an already-loaded program (emit PHP). Multi-namespace emission for a multi-package
/// project is S2c; S2b emits the existing flat form (correct for `package Main` / single-package).
pub fn transpile_program(prog: &Program, diag_src: &str) -> Result<String, String> {
    on_deep_stack(|| {
        reject_native_only_transpile(prog)?;
        let (checked, reified) = check_and_expand_reified(prog, diag_src)?;
        crate::transpile::emit_with_source(&checked, Some(diag_src), &reified)
    })
}

/// Build a standalone executable for the host from `container` (the payload container the caller
/// built from a checked program, `cli::build_role`). `input_path` names the entry (used to derive the
/// default output name); `out_path` overrides it. Delegates to `bundle::cross::build_host`, which
/// reuses this phg binary as the stub and embeds the container as a `.phorj` section. Returns a
/// one-line success message.
pub fn cmd_build(
    input_path: &str,
    container: &[u8],
    out_path: Option<&str>,
) -> Result<String, String> {
    let out = match out_path {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            let stem = std::path::Path::new(input_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| format!("cannot derive output name from {input_path}"))?;
            std::path::PathBuf::from(stem)
        }
    };
    crate::bundle::cross::build_host(container, &out)
}

/// `parse`: lex -> parse; dump the AST.
pub fn cmd_parse(src: &str) -> Result<String, String> {
    on_deep_stack(|| {
        let prog = lex_parse(src)?;
        Ok(format!("{prog:#?}\n"))
    })
}

/// `lex`: dump the token stream.
pub fn cmd_tokenize(src: &str) -> Result<String, String> {
    let tokens = lex(src).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for t in tokens {
        out.push_str(&format!("{:?} @ {}:{}\n", t.kind, t.span.line, t.span.col));
    }
    Ok(out)
}

/// `lift`: read PHP source, emit a Phorj **draft** (the inverse of `transpile`). Best-effort and
/// review-required — the output is prefixed with a `// lifted (verify)` banner so the contract is
/// visible in the file itself. Anything outside the Tier-1 lift subset is a clear `lift …` error
/// (never a silent guess). No `on_deep_stack`: the lift parser has its own depth guard.
pub fn cmd_lift(src: &str) -> Result<String, String> {
    // An error quotes the file, whose names and texts may hold anything.
    let shown = |e: String| crate::diagnostic::visible(&e).into_owned();
    let phorj = crate::lift::lifter::lift_source(src).map_err(shown)?;
    let draft = format!("{}\n{phorj}", crate::lift::LIFT_BANNER);
    // A lifted draft IS phorj source, so it leaves the tool in the formatter's canonical form — the
    // exact bytes `phg format` would write. Without this the lifter's printer shape was whatever the
    // printer happened to emit: every shipped `examples/lift/*.phg` was non-canonical, and the repo
    // format sweep (`tests/format.rs`) failed on five of them at once (2026-09-05). Formatting here
    // rather than in the printer keeps ONE canonicaliser in the codebase instead of two that can
    // drift. A draft that does not parse is emitted as written — the reader still gets the draft,
    // and `phg check` is the surface that reports why it does not parse.
    Ok(crate::cli::format_source(&draft).unwrap_or(draft))
}

/// `transpile` from one source string: lex -> parse -> **native-only ladder gate** -> check ->
/// emit PHP source. This is THE single-source PHP-emit chokepoint (Invariant 14): every caller that
/// turns inline source into PHP — the CLI (`cmd_transpile`), the playground (`transpile_json`) — goes
/// through here, so none can reach `transpile::emit` with an ungated program. Runs on the calling
/// stack (no `on_deep_stack`), which is what makes it browser-safe for the wasm playground.
pub fn transpile_source(src: &str) -> Result<String, String> {
    let raw = lex_parse(src)?;
    reject_native_only_transpile(&raw)?;
    let (prog, reified) = parse_checked_reified(src)?;
    crate::transpile::emit_with_source(&prog, Some(src), &reified)
}

/// `transpile`: [`transpile_source`] on the deep stack (the CLI entry).
pub fn cmd_transpile(src: &str) -> Result<String, String> {
    on_deep_stack(|| transpile_source(src))
}

/// `disasm`: lex -> parse -> check (gate) -> compile -> dump the bytecode the VM will execute.
/// A read-only window onto the backend: per-function instruction listings and the program-level
/// descriptor tables. The op mnemonic is `Op`'s own `Debug`, *not* a hand-written match — so a new
/// `Op` variant appears here automatically with no second match surface to drift out of lockstep
/// (see memory `op-variant-match-coupling`); the per-op annotation is display-only with a `_`
/// fall-through, so an un-annotated new op simply shows no comment rather than failing to compile.
pub fn cmd_disassemble(src: &str) -> Result<String, String> {
    on_deep_stack(|| {
        let (prog, reified) = parse_checked_reified(src)?;
        let program = compile_with(&prog, &reified).map_err(|e| e.to_string())?;
        Ok(disasm_program(&program))
    })
}

/// Resolve a human-readable annotation for an index-carrying op (the value a `Const` loads, the
/// callee of a `Call`, the field/method/variant/class a member op names). Display-only: the `_`
/// arm covers every op that needs no comment, so this never has to track the full `Op` set.
pub(super) fn annotate(op: &Op, chunk: &Chunk, p: &BytecodeProgram) -> Option<String> {
    match op {
        Op::Const(i) => chunk.consts.get(*i).map(|v| format!("{v:?}")),
        Op::Call(idx) => p
            .functions
            .get(*idx)
            .map(|f| format!("-> {}/{}", f.name, f.arity)),
        Op::GetField(i) => p.names.get(*i).map(|n| format!(".{n}")),
        Op::CallMethod(i, argc) => p.names.get(*i).map(|n| format!(".{n}(argc={argc})")),
        Op::GetFieldOrHook(f, h) | Op::SetFieldOrHook(f, h) => p
            .names
            .get(*f)
            .zip(p.names.get(*h))
            .map(|(f, h)| format!(".{f} or .{h}()")),
        Op::CallNative(i, argc) => crate::native::registry()
            .get(*i)
            .map(|n| format!("-> {}.{}(argc={argc})", n.module, n.name)),
        Op::MakeEnum(i) | Op::MatchTag(i) | Op::MatchTagName(i) => p
            .enum_descs
            .get(*i)
            .map(|d| format!("{}::{}", d.ty, d.variant)),
        Op::GetEnumField(i) => Some(format!("payload #{i}")),
        Op::MakeInstance(i) => p.class_descs.get(*i).map(|d| d.class.to_string()),
        _ => None,
    }
}

/// Format a whole [`BytecodeProgram`] as a disassembly listing. Descriptor tables are emitted only
/// when non-empty; the method table is sorted (HashMap iteration order is non-deterministic —
/// invariant #8) so the output is stable across runs.
pub(super) fn disasm_program(p: &BytecodeProgram) -> String {
    let mut out = format!(
        "phg disassemble — {} function(s), main = #{}\n",
        p.functions.len(),
        p.main
    );
    if !p.enum_descs.is_empty() {
        out.push_str("\nenum descriptors:\n");
        for (i, d) in p.enum_descs.iter().enumerate() {
            out.push_str(&format!("  #{i} {}::{}/{}\n", d.ty, d.variant, d.arity));
        }
    }
    if !p.class_descs.is_empty() {
        out.push_str("\nclass descriptors:\n");
        for (i, d) in p.class_descs.iter().enumerate() {
            out.push_str(&format!(
                "  #{i} {} {{ {} }}\n",
                d.class,
                d.fields.join(", ")
            ));
        }
    }
    if !p.methods.is_empty() {
        out.push_str("\nmethods:\n");
        let mut entries: Vec<_> = p.methods.iter().collect();
        entries.sort();
        for ((class, name), idx) in entries {
            out.push_str(&format!("  {class}::{name} -> #{idx}\n"));
        }
    }
    for (fi, f) in p.functions.iter().enumerate() {
        out.push_str(&format!("\nfn #{fi} {}/{}:\n", f.name, f.arity));
        for (ip, op) in f.chunk.code.iter().enumerate() {
            let line = f.chunk.lines.get(ip).copied().unwrap_or(0);
            match annotate(op, &f.chunk, p) {
                Some(a) => out.push_str(&format!("  {ip:>4}  L{line:<4} {op:?}  ; {a}\n")),
                None => out.push_str(&format!("  {ip:>4}  L{line:<4} {op:?}\n")),
            }
        }
    }
    out
}

// The DEC-252 drift-guard tests live in a sibling file, reached with `#[path]` so this module keeps
// its historical path `src/cli/pipeline.rs` — ~10 documents (research dossiers, MILESTONES, the
// decision register) cite that path, and `scripts/doc-guards.sh` G1 fails on every stale reference.
// Renaming a widely-cited file to make room for test fixtures is the wrong trade; moving the tests
// out satisfies Invariant 13's no-growth rule on a grandfathered file without touching the path.
#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
