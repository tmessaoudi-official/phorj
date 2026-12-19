//! Function bodies: declarations, assignments, scoped blocks, bounded loops, `if`, early returns.

use super::expr::Cx;
use super::{Rng, Shape, Sig, Ty, F_FAULT_LOOP, F_SLOT_REUSE};

pub(super) struct Local {
    pub(super) name: String,
    pub(super) ty: Ty,
    /// A `mutable` local the body may assign (loop counters are mutable but never assigned).
    pub(super) assignable: bool,
}

/// One function's text and the features it used.
pub(super) fn function(rng: &mut Rng, sigs: &[Sig], sig: &Sig) -> (String, u32) {
    let mut cx = Cx::new(rng, sigs, sig.shape, sig.ret);
    let params: Vec<String> = sig
        .params
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let name = format!("p{k}");
            cx.locals.push(Local {
                name: name.clone(),
                ty: *t,
                assignable: false,
            });
            format!("{} {name}", t.name())
        })
        .collect();
    let mut out = format!(
        "function {}({}): {} {{\n",
        sig.name,
        params.join(", "),
        sig.ret.name()
    );
    match sig.shape {
        Shape::Spin => spin_body(&mut cx, &mut out),
        Shape::FloatRelay => {
            let budget = 1 + cx.rng.below(3) as usize;
            block(&mut cx, &mut out, budget, 1);
        }
        _ => {
            let budget = 3 + cx.rng.below(6) as usize;
            block(&mut cx, &mut out, budget, 1);
        }
    }
    let ret = cx.expr(sig.ret, 3);
    out.push_str(&format!("  return {ret};\n}}\n"));
    (out, cx.features)
}

/// `while (i > 0)` over the raw first parameter: the loop a wrapped (overflowed) argument would
/// run for ~4.6e18 iterations instead of the VM's fault. `p0 + 0`, not a bare copy: the JIT's
/// pre-pass proves a param's kind only from an arithmetic use, and a slot that is `Unknown` on entry
/// and `Int` on the back-edge declines the function (queued: JIT-DECLARED-PARAM-NOT-SEEDED).
fn spin_body(cx: &mut Cx, out: &mut String) {
    out.push_str("  mutable int i = p0 + 0;\n  mutable int c = p1 % 7;\n");
    cx.locals.push(Local {
        name: "i".into(),
        ty: Ty::Int,
        assignable: false,
    });
    cx.locals.push(Local {
        name: "c".into(),
        ty: Ty::Int,
        assignable: true,
    });
    out.push_str("  while (i > 0) {\n    i = i - 1;\n");
    let budget = 1 + cx.rng.below(2) as usize;
    block(cx, out, budget, 2);
    out.push_str("    c = c + 1;\n  }\n");
}

fn indent(depth: usize) -> String {
    "  ".repeat(depth)
}

fn block(cx: &mut Cx, out: &mut String, budget: usize, depth: usize) {
    let mark = cx.locals.len();
    for _ in 0..budget {
        statement(cx, out, depth);
    }
    cx.locals.truncate(mark);
}

fn statement(cx: &mut Cx, out: &mut String, depth: usize) {
    let ind = indent(depth);
    let roll = cx.rng.below(100);
    let can_nest = depth < 3;
    match roll {
        0..=29 => declare(cx, out, &ind),
        30..=49 => {
            if !assign(cx, out, &ind) {
                declare(cx, out, &ind);
            }
        }
        50..=61 if can_nest => {
            let n = cx.next_id();
            let bound = cx.rng.below(9);
            out.push_str(&format!(
                "{ind}mutable int k{n} = 0;\n{ind}while (k{n} < {bound}) {{\n{ind}  k{n} = k{n} + 1;\n"
            ));
            cx.locals.push(Local {
                name: format!("k{n}"),
                ty: Ty::Int,
                assignable: false,
            });
            let budget = 1 + cx.rng.below(3) as usize;
            cx.loops += 1;
            block(cx, out, budget, depth + 1);
            cx.loops -= 1;
            out.push_str(&format!("{ind}}}\n"));
        }
        62..=69 if can_nest && cx.shape != Shape::FloatRelay => {
            let n = cx.next_id();
            let start = cx.expr(Ty::Int, 2);
            out.push_str(&format!(
                "{ind}mutable int d{n} = ({start}) % 24;\n{ind}while (d{n} > 0) {{\n{ind}  d{n} = d{n} - 1;\n"
            ));
            cx.locals.push(Local {
                name: format!("d{n}"),
                ty: Ty::Int,
                assignable: false,
            });
            let budget = 1 + cx.rng.below(2) as usize;
            cx.loops += 1;
            block(cx, out, budget, depth + 1);
            cx.loops -= 1;
            out.push_str(&format!("{ind}}}\n"));
        }
        70..=79 if can_nest => {
            // A scoped block: a local declared after it reuses its slots.
            out.push_str(&format!("{ind}{{\n"));
            let budget = 1 + cx.rng.below(3) as usize;
            block(cx, out, budget, depth + 1);
            out.push_str(&format!("{ind}}}\n"));
            cx.after_block = true;
        }
        80..=91 if can_nest => {
            let c = cx.expr(Ty::Bool, 2);
            out.push_str(&format!("{ind}if ({c}) {{\n"));
            let budget = 1 + cx.rng.below(2) as usize;
            block(cx, out, budget, depth + 1);
            out.push_str(&format!("{ind}}} else {{\n"));
            let budget = 1 + cx.rng.below(2) as usize;
            block(cx, out, budget, depth + 1);
            out.push_str(&format!("{ind}}}\n"));
        }
        92..=95 => {
            let c = cx.expr(Ty::Bool, 2);
            let r = cx.expr(cx.ret_ty(), 2);
            out.push_str(&format!("{ind}if ({c}) {{\n{ind}  return {r};\n{ind}}}\n"));
        }
        96 if cx.shape == Shape::Worker => fault_loop(cx, out, &ind),
        _ => declare(cx, out, &ind),
    }
}

fn declare(cx: &mut Cx, out: &mut String, ind: &str) {
    let ty = cx.local_ty();
    let e = cx.expr(ty, 3);
    let n = cx.next_id();
    let mutable = cx.rng.pct(50);
    if cx.after_block {
        cx.features |= F_SLOT_REUSE;
    }
    let kw = if mutable { "mutable " } else { "" };
    out.push_str(&format!("{ind}{kw}{} v{n} = {e};\n", ty.name()));
    cx.locals.push(Local {
        name: format!("v{n}"),
        ty,
        assignable: mutable,
    });
}

fn assign(cx: &mut Cx, out: &mut String, ind: &str) -> bool {
    let targets: Vec<(String, Ty)> = cx
        .locals
        .iter()
        .filter(|l| l.assignable)
        .map(|l| (l.name.clone(), l.ty))
        .collect();
    if targets.is_empty() {
        return false;
    }
    let (name, ty) = targets[cx.rng.below(targets.len() as u64) as usize].clone();
    let e = cx.expr(ty, 3);
    let rhs = if ty != Ty::Bool && cx.ops_allowed(ty) && cx.rng.pct(50) {
        format!("{name} + {e}") // the accumulator shape
    } else {
        e
    };
    out.push_str(&format!("{ind}{name} = {rhs};\n"));
    true
}

/// An accumulator whose loop has no bound the VM ever reaches: it ends by the overflow fault. The
/// outer-guard elision (JIT-RANGEACC-GUARD-ANY-CMP) once dropped the check and looped forever.
fn fault_loop(cx: &mut Cx, out: &mut String, ind: &str) {
    let n = cx.next_id();
    let start = cx.expr(Ty::Int, 1);
    let guard = cx.rng.pick(&[">= 1", "> 0", "!= 0", "< 100"]);
    let big = cx.rng.pick(&[
        "2305843009213693952",
        "4611686018427387904",
        "-4611686018427387904",
    ]);
    out.push_str(&format!(
        "{ind}mutable int a{n} = {start};\n{ind}mutable int j{n} = 1;\n\
         {ind}while (j{n} {guard}) {{\n{ind}  a{n} = a{n} + {big};\n{ind}  j{n} = j{n} + 1;\n{ind}}}\n"
    ));
    cx.locals.push(Local {
        name: format!("a{n}"),
        ty: Ty::Int,
        assignable: false,
    });
    cx.features |= F_FAULT_LOOP;
}
