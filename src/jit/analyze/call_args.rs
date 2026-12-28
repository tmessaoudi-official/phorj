//! What the calls of a graph say about the parameters of its functions.
//!
//! `Kind::Unknown` is two things. While the fixpoint runs it is "not known yet" and gives way to any kind. At
//! its end it is "not known at all": the value may be an int, a float or a bool (`mid<T>(T a)` as the entry),
//! and one word looks like another. A parameter such a value reaches has no kind either, whatever its other
//! calls pass: it is MIXED, so no operation that needs the kind takes it. Typed after the other calls, float
//! bits were compared as an int and an int was read as the handle of a string (JIT-UNKNOWN-ARGUMENT-TYPED).

use super::*;

/// A number or a bool: one word that owns nothing.
fn plain(k: Kind) -> bool {
    matches!(k, Kind::Int | Kind::Float | Kind::Bool)
}

impl UbDiscovery {
    /// A call of `callee` with `sig`.
    pub(in crate::jit) fn call(&mut self, info: &UbGraphInfo, callee: usize, sig: Vec<Kind>) {
        self.crossed.push((callee, sig.clone()));
        self.call_sigs.push((callee, info.provisional_sig(sig)));
    }

    /// The call a list or map native makes of its lambda `f`: ints only, what it captured
    /// (`Op::MakeClosure` takes nothing else) and the elements. So none is a placeholder, and none is
    /// unknown at the end (`crossed`).
    pub(in crate::jit) fn call_with_ints(&mut self, program: &BytecodeProgram, f: usize) {
        self.call_sigs
            .push((f, vec![Kind::Int; program.functions[f].arity]));
    }
}

impl UbGraphInfo {
    /// Whether parameter `slot` of `callee` receives plain values of more than one kind.
    pub(in crate::jit) fn is_mixed(&self, callee: usize, slot: usize) -> bool {
        self.mixed.contains(&(callee, slot))
    }

    /// Joins the argument kinds of one walk into `param_over`; whether that changed anything.
    pub(in crate::jit) fn merge_call_args(
        &mut self,
        program: &BytecodeProgram,
        sigs: Vec<(usize, Vec<Kind>)>,
    ) -> Result<bool, JitError> {
        let mut changed = false;
        for (callee, mut sig) in sigs {
            // A union the checker declared (`dyn_params`) carries its tag; elsewhere two families of values
            // meet at a type parameter.
            let dyn_params = &program.functions[callee].dyn_params;
            let is_dyn = |i: usize| dyn_params.get(i).copied().unwrap_or(false);
            let known = self.param_over[callee].clone();
            for (i, k) in sig.iter_mut().enumerate() {
                let before = known.as_ref().and_then(|p| p.get(i)).copied();
                let differ = before.is_some_and(|p| p != *k && plain(p) && plain(*k));
                if differ && !is_dyn(i) {
                    changed |= self.mix(callee, i);
                }
                if self.is_mixed(callee, i) {
                    // Without a kind the callee frees nothing, and nobody else would.
                    if !plain(*k) && *k != Kind::Unknown {
                        return Err(JitError::Unsupported(format!(
                            "unboxed: a {k:?} argument meets plain values of several kinds"
                        )));
                    }
                    *k = Kind::Unknown;
                }
            }
            // `mix` may have cleared a cell of it.
            let Some(prev) = self.param_over[callee].clone() else {
                self.param_over[callee] = Some(sig);
                changed = true;
                continue;
            };
            if prev == sig {
                continue;
            }
            let Some(joined) = join_unknown_bottom(&prev, &sig) else {
                return Err(JitError::Unsupported(
                    "unboxed: conflicting call argument kinds (deferred)".to_string(),
                ));
            };
            // A `Dyn` the join BUILT (neither side was `Dyn`) is sound only at a declared union. Anywhere
            // else a string and a plain value meet: decline rather than compile a union the program never had.
            let invented = joined.iter().enumerate().any(|(i, k)| {
                *k == Kind::Dyn
                    && prev.get(i) != Some(&Kind::Dyn)
                    && sig.get(i) != Some(&Kind::Dyn)
                    && !is_dyn(i)
            });
            if invented {
                return Err(JitError::Unsupported(format!(
                    "unboxed: call argument kinds {prev:?} vs {sig:?} meet at a param not declared a union"
                )));
            }
            if joined != prev {
                self.param_over[callee] = Some(joined);
                changed = true;
            }
        }
        Ok(changed)
    }

    /// At the end of the fixpoint, with the kinds each call really passes in `crossed`: an argument still
    /// `Unknown` mixes the parameter it reaches, unless the callee's own code or declaration types it. The
    /// entry's parameters come from the VM, whatever the graph's own calls of it pass. Whether that changed
    /// anything: the fixpoint then goes on.
    pub(in crate::jit) fn settle_unknown_args(
        &mut self,
        program: &BytecodeProgram,
        crossed: &[(usize, Vec<Kind>)],
    ) -> Result<bool, JitError> {
        let mut unknown: Vec<(usize, usize)> = Vec::new();
        for (callee, sig) in crossed {
            let cells = sig.iter().enumerate();
            unknown.extend(
                cells
                    .filter(|(_, k)| **k == Kind::Unknown)
                    .map(|(i, _)| (*callee, i)),
            );
        }
        if self.entry_loop.is_none() {
            let entry = self.entry_idx;
            unknown.extend((0..program.functions[entry].arity).map(|i| (entry, i)));
        }
        unknown.sort_unstable();
        unknown.dedup();
        let mut changed = false;
        for (callee, i) in unknown {
            let over = self.param_over[callee].as_ref().and_then(|p| p.get(i));
            let Some(k) = over.copied().filter(|k| *k != Kind::Unknown) else {
                continue;
            };
            let proven = unboxed_proven_param_kinds(program, callee);
            if proven.get(i).copied().flatten().is_some() {
                continue;
            }
            if plain(k) {
                changed |= self.mix(callee, i);
            } else if callee != self.entry_idx {
                // The entry is judged by what the VM can hand it (`compile_unboxed`).
                return Err(JitError::Unsupported(format!(
                    "unboxed: an argument of unknown kind meets {k:?} at a parameter of `{}`",
                    program.functions[callee].name
                )));
            }
        }
        Ok(changed)
    }

    /// Marks the parameter mixed; whether it was not before.
    fn mix(&mut self, callee: usize, slot: usize) -> bool {
        if let Some(cell) = self.param_over[callee]
            .as_mut()
            .and_then(|p| p.get_mut(slot))
        {
            *cell = Kind::Unknown;
        }
        self.mixed.insert((callee, slot))
    }
}
