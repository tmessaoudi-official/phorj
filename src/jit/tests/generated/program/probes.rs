//! Probe functions: the fixed skeleton each 2026-12-09 JIT defect needed, with random constants,
//! guards and operators. Random bodies reach these shapes too rarely (the range-accumulator elision,
//! for one, needs a straight-line constant prefix and exactly one outer loop; the enum-payload proof
//! needs a BARE param as the payload), so each probe writes its skeleton directly. Every probe ends
//! on the VM: a loop guard that is never false only runs an accumulator that overflows within a few
//! iterations.

use super::expr::{float_lit, int_lit};
use super::{
    Probe, Rng, Ty, F_CONST_TABLE, F_ENUM_BOOL, F_ENUM_FLOAT, F_FAULT_LOOP, F_FLOAT_UNPROVEN,
    F_NULL_TEST, F_RANGE_ACC, F_REM_POW2, F_SLOT_REUSE,
};

/// `(params, return)` of a probe.
pub(super) fn signature(probe: Probe, rng: &mut Rng) -> (Vec<Ty>, Ty) {
    match probe {
        Probe::Accum | Probe::Reuse => (vec![Ty::Int], Ty::Int),
        Probe::FloatMatch => (vec![Ty::Float, Ty::Int], Ty::Float),
        Probe::Payload if rng.pct(50) => (vec![Ty::Float], Ty::Float),
        Probe::Payload => (vec![Ty::Bool, Ty::Int], Ty::Bool),
        Probe::Optional => (vec![Ty::OptInt, Ty::Int, Ty::OptBool], Ty::Int),
        Probe::Table => (vec![Ty::Int, Ty::Bool], Ty::Int),
    }
}

/// The body (between the signature line and the closing brace) and its features.
pub(super) fn body(probe: Probe, params: &[Ty], rng: &mut Rng) -> (String, u32) {
    match probe {
        Probe::Accum => accum(rng),
        Probe::Reuse => reuse(rng),
        Probe::FloatMatch => float_match(rng),
        Probe::Payload => payload(params, rng),
        Probe::Optional => optional(rng),
        Probe::Table => table(rng),
    }
}

const BIG: &[&str] = &[
    "2305843009213693952",
    "4611686018427387904",
    "-4611686018427387904",
];

/// An accumulator over one outer counted loop, the elision's v1 shape: bounded by `<` (a literal or
/// the never-written `p0`, which the driver keeps small), where the elision may drop the checks, or
/// guarded by a comparison that never fails, where only the overflow fault ends the loop.
fn accum(rng: &mut Rng) -> (String, u32) {
    let acc0 = rng.below(10);
    let (guard, step, mut f) = if rng.pct(50) {
        let bound = if rng.pct(30) {
            "p0".to_string()
        } else {
            rng.below(60).to_string()
        };
        let step = if rng.pct(40) {
            rng.pick(BIG).to_string()
        } else {
            rng.below(1000).to_string()
        };
        (format!("< {bound}"), step, F_RANGE_ACC)
    } else {
        let guard = rng.pick(&[">= 1", "> 0", "!= 0"]).to_string();
        (guard, rng.pick(BIG).to_string(), F_FAULT_LOOP)
    };
    let mut out = format!(
        "  mutable int acc = {acc0};\n  mutable int i = 1;\n  while (i {guard}) {{\n    acc = acc + {step};\n"
    );
    if rng.pct(30) {
        // A non-nested inner counted loop: the v2 shape the elision also models.
        out.push_str(&format!(
            "    mutable int j = 0;\n    while (j < {}) {{\n      acc = acc + {};\n      j = j + 1;\n    }}\n",
            rng.below(6),
            rng.below(50)
        ));
        f |= F_RANGE_ACC;
    }
    out.push_str("    i = i + 1;\n  }\n  return acc;\n");
    (out, f)
}

/// A block-scoped local in the entry prefix whose position a later declaration reuses, then
/// `% 2^m` on the reused slot, whose value the driver makes negative most of the time.
fn reuse(rng: &mut Rng) -> (String, u32) {
    let body = format!(
        "  {{\n    int a = {};\n    mutable int k = 0;\n    while (k < {}) {{\n      k = k + 1;\n    }}\n  }}\n  \
         int b = p0 - {};\n  return b % {};\n",
        rng.below(8),
        rng.below(5),
        rng.below(30),
        rng.pick(&["2", "4", "8", "16"])
    );
    (body, F_SLOT_REUSE | F_REM_POW2)
}

/// Optional params read by `??` and `if (var …)`, and handed to another function, in a loop so that
/// the first call already compiles. A driver passes `null` for some of them.
fn optional(rng: &mut Rng) -> (String, u32) {
    let mut out = format!(
        "  mutable int r = {};\n  mutable int k = 0;\n  while (k < {}) {{\n",
        int_lit(rng),
        1 + rng.below(4)
    );
    for _ in 0..1 + rng.below(4) {
        let lit = int_lit(rng);
        let line = match rng.below(5) {
            0 => format!("r = r - (p0 ?? {lit});"),
            1 => format!("r = r + orElse(p0, {lit});"),
            2 => format!("r = r + orElse(p1, {lit}) * (p0 ?? p1);"),
            3 => format!("if (var x = p0) {{ r = r + x * k; }} else {{ r = {lit}; }}"),
            _ => format!("if (p2 ?? {}) {{ r = r + {lit}; }}", rng.pct(50)),
        };
        out.push_str(&format!("    {line}\n"));
    }
    out.push_str("    k = k + 1;\n  }\n  return r;\n");
    (out, F_NULL_TEST)
}

/// Constant tables read by a key they have, or, one time in ten, by one they may lack, which faults.
fn table(rng: &mut Rng) -> (String, u32) {
    let mut out = format!(
        "  mutable int r = {};\n  mutable int k = 0;\n  while (k < {}) {{\n",
        rng.below(9),
        1 + rng.below(4)
    );
    for _ in 0..1 + rng.below(4) {
        let line = match rng.below(11) {
            0 => "r = r + Tab.NEAR[k % 3];",
            1 => "r = r + Tab.GAPS[if (known(p0)) { p0 } else { 1000 }];",
            2 => "r = r - Tab.SIDES[p1];",
            3 => "r = r * 3 + Tab.ITEMS[k % 3];",
            4 => "if (Tab.REALS[7 * (k % 2)] < 0.0) { r = r - 1; }",
            5 => "if (Map.has(Tab.NEAR, p0)) { r = r + Tab.NEAR[p0]; }",
            6 => "r = r + Tab.NAMES[Tab.KEYS[k % 3]];",
            7 => "r = r - Tab.NAMES[\"name{k % 2 * 2 + 1}\"];",
            8 => "if (Map.has(Tab.NAMES, \"name{p0}\")) { r = r + Tab.NAMES[\"name{p0}\"]; }",
            9 => "if (Map.has(Tab.NAMES, \"a name too long for a slot {k}\")) { r = r + 2; }",
            _ if rng.pct(30) => rng.pick(&[
                "r = r + Tab.GAPS[p0];",
                "r = r + Tab.ITEMS[k];",
                "r = r + Tab.NAMES[\"name{k}\"];",
            ]),
            _ => "if (known(k)) { r = r + 1; }",
        };
        out.push_str(&format!("    {line}\n"));
    }
    out.push_str("    k = k + 1;\n  }\n  return r;\n");
    (out, F_CONST_TABLE)
}

/// A float param whose only use is float arithmetic across a `match`, whose jumps erase the proof the
/// operators give: only the declaration says it is a float.
fn float_match(rng: &mut Rng) -> (String, u32) {
    let op = rng.pick(&["*", "+", "-"]);
    let lit = float_lit(rng);
    let int_arm = if rng.pct(50) { "(x as float)" } else { "1.5" };
    let scrut = if rng.pct(80) { "new I(p1)" } else { "new IN()" };
    let body =
        format!("  return p0 {op} match ({scrut}) {{ I(x) => {int_arm}, IN() => {lit} }};\n");
    (body, F_FLOAT_UNPROVEN)
}

/// A bare param as an enum payload, after a short loop so the first call already compiles.
fn payload(params: &[Ty], rng: &mut Rng) -> (String, u32) {
    let spin = format!(
        "  mutable int k = 0;\n  while (k < {}) {{\n    k = k + 1;\n  }}\n",
        1 + rng.below(3)
    );
    if params[0] == Ty::Float {
        // `FN() => p0`, not a literal: a `Float` literal arm next to an `Int`-proven `y` would make the
        // arms disagree and the JIT decline, hiding the wrong proof.
        let body = format!("{spin}  return match (new F(p0)) {{ F(y) => y, FN() => p0 }};\n");
        (body, F_ENUM_FLOAT)
    } else {
        let other = int_lit(rng);
        let body = format!(
            "{spin}  return match (new B(p0)) {{ B(z) => z && (p1 != {other}), BN() => false }};\n"
        );
        (body, F_ENUM_BOOL)
    }
}
