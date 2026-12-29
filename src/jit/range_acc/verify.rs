//! The task-9 ladder VERIFICATION attempt — one try at a given outer trip/counter bound `G`.
//!
//! Split out of `mod.rs` alongside `walk.rs` when the conditional-accumulator extension (DEC-425)
//! pushed the module past Invariant 13's hard cap. The division of labour: `mod.rs` decides whether a
//! loop is in scope and walks the `G` ladder, `walk.rs` interprets one trip through the body, and this
//! file is the two-pass attempt at a single `G` — collect site growths, solve the accumulator
//! envelopes, re-walk with real intervals. Each pass repeats its walk until what the locals carry from
//! one round to the next stands still (`carried.rs`).

use super::*;

/// One verification attempt at outer trip/counter bound `g`: pass A (collect site growths
/// with accumulator reads unknown), solve the accumulator envelopes, pass B (full intervals +
/// elide marks + i64-fit checks).
#[allow(clippy::too_many_arguments)] // analysis plumbing
pub(super) fn verify_with_g(
    func: &crate::chunk::Function,
    reach: &[bool],
    slots: &[Cell],
    counter: usize,
    acc_slots: &[(usize, i64)],
    inners: &[Inner],
    h: usize,
    e: usize,
    g: i64,
) -> Option<AccElision> {
    let code = &func.chunk.code;
    let is_acc = |s: usize| acc_slots.iter().any(|&(a, _)| a == s);
    let base_env = |acc_iv: &dyn Fn(usize) -> Option<(i128, i128)>| -> Vec<AbsVal> {
        (0..slots.len())
            .map(|s| {
                if s == counter {
                    return AbsVal {
                        acc_src: Some(s),
                        ..AbsVal::int(0, g as i128)
                    };
                }
                if let Some(iv) = acc_iv(s) {
                    return AbsVal {
                        iv: Some(iv),
                        coll: None,
                        acc_src: Some(s),
                        growth: None,
                    };
                }
                match slots[s] {
                    Cell::Int(c) => AbsVal::int(c as i128, c as i128),
                    Cell::Coll(coll) => AbsVal {
                        iv: None,
                        coll: Some(coll),
                        acc_src: None,
                        growth: None,
                    },
                    Cell::Other => AbsVal::none(),
                }
            })
            .collect()
    };

    // Pass A: accumulator reads are UNKNOWN (poison) — collect per-site EFFECTIVE growth
    // intervals (already multiplied by the enclosing inner trip counts).
    let env_a = base_env(&|s| if is_acc(s) { Some((0, 0)) } else { None });
    let site_growth = Carried::settle(code, reach, |carried| {
        let mut sites: Vec<(usize, (i128, i128))> = Vec::new();
        walk_body(
            func,
            reach,
            h,
            e,
            env_a.clone(),
            carried,
            true,
            &is_acc,
            counter,
            inners,
            &mut sites,
            None,
        )?;
        Some(sites)
    })?;

    // Solve the envelopes: acc ∈ acc0 + G·[Σ min(growth.lo, 0), Σ max(growth.hi, 0)].
    let mut acc_iv: Vec<(usize, (i128, i128))> = Vec::new();
    for &(s, init) in acc_slots {
        let sites: Vec<(i128, i128)> = site_growth
            .iter()
            .filter(|(slot, _)| *slot == s)
            .map(|(_, iv)| *iv)
            .collect();
        if sites.is_empty() {
            return None;
        }
        let round = sites.iter().try_fold((0_i128, 0_i128), |(lo, hi), iv| {
            Some((lo.checked_add(iv.0.min(0))?, hi.checked_add(iv.1.max(0))?))
        })?;
        let (lo, hi) = times(round, g as i128)?;
        let iv = (lo.checked_add(init as i128)?, hi.checked_add(init as i128)?);
        if !fits_i64(iv) {
            return None;
        }
        acc_iv.push((s, iv));
    }

    // Pass B: full intervals → elide marks + fit checks.
    let lookup = |s: usize| acc_iv.iter().find(|(a, _)| *a == s).map(|(_, iv)| *iv);
    let env_b = base_env(&lookup);
    let proven = Carried::settle(code, reach, |carried| {
        let mut proven = vec![false; code.len()];
        walk_body(
            func,
            reach,
            h,
            e,
            env_b.clone(),
            carried,
            false,
            &is_acc,
            counter,
            inners,
            &mut Vec::new(),
            Some(&mut proven),
        )?;
        Some(proven)
    })?;
    // Every accumulator site must itself be proven (else its elision assumption is void).
    for (ip, op) in code.iter().enumerate() {
        if !(h..=e).contains(&ip) {
            continue;
        }
        if matches!(op, Op::SetLocal(t) if is_acc(*t)) && !proven[ip - 1] {
            return None;
        }
    }
    Some(AccElision {
        proven,
        guards: Vec::new(),
    })
}
