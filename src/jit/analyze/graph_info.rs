//! The per-graph FIXPOINT STATE for the unboxed path (Invariant 13 split out of `analyze/mod.rs`).
//!
//! One cohesive unit: everything the cross-function fixpoint accumulates about a call graph —
//! per-function return kinds, call-site parameter overrides (`param_over`), method receiver classes
//! and instance field signatures — plus [`UbGraphInfo::param_kinds`], which merges those recordings
//! with the compiler-stamped checker facts into a function's FINAL param kinds.
//!
//! Split because the module had reached its frozen size baseline and this is the natural seam: the
//! rest of `analyze` WALKS bytecode, this HOLDS what the walk learned across functions. Bodies moved
//! verbatim.

use super::*;
use crate::jit::loops::LoopSeed;

/// Per-graph cross-function facts for the unboxed path, produced by [`resolve_unboxed_graph`]'s
/// fixpoint: each function's return KIND (`None` until computed — callers assume `Int`) and,
/// for method bodies, the receiver class injected as param 0 (`this`). Both are read by the
/// analyze pass AND by `build_body_unboxed` (which re-runs analyze on the stable facts).
#[derive(Clone, Debug, Default)]
pub(in crate::jit) struct UbGraphInfo {
    pub(in crate::jit) ret_kinds: Vec<Option<Kind>>,
    pub(in crate::jit) this_inst: Vec<Option<usize>>,
    /// Per-CLASS field kinds (not in layout order but numbered by `inst_fields.rs`; every `MakeInstance`
    /// site of a class must agree, ownership-normalized). `Int` fields are raw words; `Str`
    /// fields are handle words the instance OWNS (released with it, runtime-bit-gated).
    pub(in crate::jit) field_kinds: Vec<Option<Vec<Kind>>>,
    /// Per-FUNCTION param-kind overrides recorded from CALL SITES that pass handle args
    /// (a string argument MOVES into the callee — normalized `Str(Owned)`); all sites must
    /// agree. `None` = no override (usage-proven kinds apply); `Unknown` cells = no override
    /// for that one param.
    pub(in crate::jit) param_over: Vec<Option<Vec<Kind>>>,
    /// The parameters `(function, slot)` that receive plain values of more than one kind ([`super::call_args`]).
    pub(in crate::jit) mixed: std::collections::BTreeSet<(usize, usize)>,
    /// Per function, which parameters are lent ([`super::lent`]); `None` until settled.
    pub(in crate::jit) lent: Vec<Option<Vec<bool>>>,
    /// The graph-wide THROWN class (v1: a single throwable class per graph, else fallback) —
    /// types every catch pad's incoming value.
    pub(in crate::jit) thrown_class: Option<usize>,
    /// The graph's ENTRY function index. The `str_params` seed (declared-`string` params →
    /// `Str(Borrowed)`) applies ROOT-ONLY: seeding an internal callee would clobber its
    /// call-site-proven `Str(Owned)` args (the moved-in ownership → a leak). Internal callees
    /// receive their str kinds from `param_over` (call-site facts); only the root, whose args
    /// arrive marshalled by `run_unboxed`, is seeded here. [DEC-333 R3-comp-F1 / R2-B6]
    pub(in crate::jit) entry_idx: usize,
    /// The `enum_descs` base index of the injected canonical `Core.Json` ADT, iff the program
    /// stamped [`BytecodeProgram::canonical_json`] (three-conjunct: `injected` + name `Json` +
    /// the 7-variant prelude shape). `None` = no canonical Json in the program (a user look-alike
    /// `enum Json` never sets it). The Json-ADT op arms read THIS to map a `MakeEnum`/`MatchTag`
    /// descriptor index to its relative tag 0..6 (Null..Object) — never by sniffing `enum_descs`
    /// shape. [DEC-333 R2-safety-F5 / R4-corr-2]
    #[allow(dead_code)] // read by the 5b Json-ADT arms; kept dead until they land.
    pub(in crate::jit) canonical_json: Option<u32>,
    /// Set by [`Self::ret_of`] when it answers the `Int` PLACEHOLDER (the callee's return kind is
    /// not resolved yet). A walk resets it at its start; once it is set, a call sig the walk
    /// records may carry the placeholder as if it were a real `Int` (`h(g(y))` with `g` a float
    /// function not analyzed yet), so [`Self::provisional_sig`] lowers its `Int` cells to the
    /// join's bottom and the next round, with `g` resolved, records the real kind. Without it the
    /// placeholder joined the real `Float` into a union param the checker never typed, and
    /// `phg run` panicked (JIT-FIXPOINT-PLACEHOLDER-INT, deep review 2026-12-09).
    pub(in crate::jit) placeholder_read: std::cell::Cell<bool>,
    /// Set when the entry is a loop compiled on its own ([`crate::jit::loops`]).
    pub(in crate::jit) entry_loop: Option<LoopSeed>,
}

impl UbGraphInfo {
    pub(in crate::jit) fn new(
        n: usize,
        n_classes: usize,
        entry_idx: usize,
        canonical_json: Option<u32>,
    ) -> Self {
        Self {
            ret_kinds: vec![None; n],
            this_inst: vec![None; n],
            field_kinds: vec![None; n_classes],
            param_over: vec![None; n],
            mixed: std::collections::BTreeSet::new(),
            lent: vec![None; n],
            thrown_class: None,
            entry_idx,
            canonical_json,
            placeholder_read: std::cell::Cell::new(false),
            entry_loop: None,
        }
    }
    /// The parameters `func_idx` hands back when it returns: empty but for a loop entry.
    pub(in crate::jit) fn loop_outs(&self, func_idx: usize) -> &[usize] {
        match &self.entry_loop {
            Some(seed) if func_idx == self.entry_idx => &seed.outs,
            _ => &[],
        }
    }
    /// The kind a `GetField` of the field numbered `j` (`inst_fields.rs`) of class `c` yields (`None` = the
    /// class's signature is not yet recorded — the fixpoint retries).
    pub(in crate::jit) fn field_kind(&self, c: usize, j: usize) -> Option<Kind> {
        self.field_kinds.get(c)?.as_ref()?.get(j).copied()
    }
    /// The kind a caller's stack receives from calling `callee` (`Int` until the fixpoint
    /// fills it — the pre-object behavior, so pure-int graphs converge in one pass).
    pub(in crate::jit) fn ret_of(&self, callee: usize) -> Kind {
        self.ret_kinds
            .get(callee)
            .copied()
            .flatten()
            .unwrap_or_else(|| {
                self.placeholder_read.set(true);
                Kind::Int
            })
    }
    /// A call sig as the walk may record it: unchanged unless the walk has read a placeholder
    /// return, in which case every `Int` cell becomes `Unknown` (see [`Self::placeholder_read`]).
    /// A genuine `Int` is only delayed one round: the join keeps `Int` over `Unknown`.
    pub(in crate::jit) fn provisional_sig(&self, sig: Vec<Kind>) -> Vec<Kind> {
        if !self.placeholder_read.get() {
            return sig;
        }
        sig.into_iter()
            .map(|k| if k == Kind::Int { Kind::Unknown } else { k })
            .collect()
    }
    /// Effective param kinds for `func_idx`: the usage-proven seeds, with a method body's
    /// slot 0 overridden to its receiver class (`this` arrives as a BORROWED instance handle)
    /// and declared scalar-union params seeded `Dyn` (`dyn_params` — the compiler-stamped
    /// checker fact; slot-aligned, so it applies LAST and wins over both usage proofs and
    /// call-site overrides: the declaration is ground truth, and Dyn is the superset every
    /// dynable site kind crosses into).
    pub(in crate::jit) fn param_kinds(
        &self,
        func_idx: usize,
        proven: &[Option<Kind>],
        func: &crate::chunk::Function,
    ) -> Vec<Kind> {
        if let (Some(seed), true) = (&self.entry_loop, func_idx == self.entry_idx) {
            return seed.params.clone();
        }
        let mut pk: Vec<Kind> = (0..func.arity)
            .map(|s| proven.get(s).copied().flatten().unwrap_or(Kind::Unknown))
            .collect();
        // Call-site-recorded overrides (handle args) beat usage proofs (a str param feeding
        // MakeInstance is usage-proven "Int" by the conservative pre-pass — the override wins).
        if let Some(Some(over)) = self.param_over.get(func_idx) {
            for (s, k) in over.iter().enumerate() {
                if *k != Kind::Unknown {
                    if let Some(slot) = pk.get_mut(s) {
                        *slot = *k;
                    }
                }
            }
        }
        if let Some(c) = self.this_inst.get(func_idx).copied().flatten() {
            // L2b: `this` compiles OWNED only when the sig merge proved EVERY call site
            // passes an owned dying receiver (the fluent-chain shape — the site TRANSFERS
            // the word and the method's teardown releases the husk). Any borrowed site,
            // or no sig yet, keeps the safe borrowed compile.
            let own = match self.param_over.get(func_idx) {
                Some(Some(over)) => match over.first() {
                    Some(Kind::Inst(c2, Own::Owned)) if *c2 == c => Own::Owned,
                    _ => Own::Borrowed,
                },
                _ => Own::Borrowed,
            };
            if let Some(p0) = pk.get_mut(0) {
                *p0 = Kind::Inst(c, own);
            }
        }
        // W7: the declared-union seed — WITHOUT it, a mid-chain method that both takes and
        // consumes the union param deadlocks the fixpoint (its walk can't finish until the
        // param is Dyn; the param can't join to Dyn until later chain sites are reached).
        for (s, is_dyn) in func.dyn_params.iter().enumerate() {
            if *is_dyn {
                if let Some(slot) = pk.get_mut(s) {
                    *slot = Kind::Dyn;
                }
            }
        }
        // DEC-333 [R3-comp-F1 / R2-B6]: seed declared-`string` params of the ROOT function to
        // `Str(Borrowed)`. Root-only — `run_unboxed` marshals the entry's args into fresh
        // untagged ctx handles the body borrows (never releases); an internal callee gets its
        // str kinds from `param_over` (call-site ownership), so seeding it would demote a
        // proven `Str(Owned)` and leak the moved-in word. Guarded on `Unknown` so a call-site
        // or usage proof (never `Str` in practice for a declared-string param, but defensive)
        // is never overwritten — the fail-closed direction. A declared scalar is seeded the same way:
        // the value of a `T?` that is there is a `T`, and a `null` never enters (`run_unboxed`).
        if func_idx == self.entry_idx {
            for (s, slot) in pk.iter_mut().enumerate() {
                if *slot != Kind::Unknown {
                    continue;
                }
                if func.str_params.get(s) == Some(&true) {
                    *slot = Kind::Str(Own::Borrowed);
                } else if let Some(declared) = declared_kind(func, s) {
                    *slot = declared;
                }
            }
        }
        // Call sites record a collection as owned; a lent one stays the caller's.
        for (s, k) in pk.iter_mut().enumerate() {
            let own = match k {
                Kind::IntList(own) | Kind::StrList(own) | Kind::StrIntMap(own) => own,
                _ => continue,
            };
            if self.is_lent(func_idx, s) {
                *own = Own::Borrowed;
            }
        }
        pk
    }
}
