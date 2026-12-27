//! Typed expressions. Float arithmetic only in a [`Shape::FloatLeaf`]; elsewhere a float is a
//! variable or a call result passed on (the unboxed JIT declines float ops next to a call).

use super::stmt::Local;
use super::{
    Rng, Shape, Sig, Ty, F_CALL, F_DIV, F_ENUM_BOOL, F_ENUM_FLOAT, F_ENUM_INT, F_FLOAT_ARG,
    F_FLOAT_RELAY, F_NEG_FLOAT, F_NEG_INT, F_OVERFLOW_ARG, F_REM_POW2,
};

pub(super) struct Cx<'a> {
    pub(super) rng: &'a mut Rng,
    sigs: &'a [Sig],
    pub(super) shape: Shape,
    ret: Ty,
    pub(super) locals: Vec<Local>,
    pub(super) features: u32,
    /// A scoped block has closed: the next declaration may reuse its slots.
    pub(super) after_block: bool,
    /// How many loops enclose the statement being written. Inside one, a call may only target a
    /// function that makes no calls (JIT-GEN-NO-WORK-BUDGET): otherwise each loop multiplies the cost
    /// of a callee whose own loops call further loops, and one program ran 9.7 s on the oracle.
    pub(super) loops: u32,
    ids: usize,
}

/// Literals near the `i64` edges are there to provoke overflow faults on purpose.
pub(super) fn int_lit(rng: &mut Rng) -> String {
    if rng.pct(3) {
        return rng
            .pick(&[
                "4611686018427387904",
                "2305843009213693952",
                "9223372036854775807",
                "-4611686018427387904",
                "1000000007",
            ])
            .to_string();
    }
    (rng.below(40) as i64 - 9).to_string()
}

pub(super) fn float_lit(rng: &mut Rng) -> String {
    rng.pick(&[
        "0.5", "1.5", "-2.25", "3.0", "0.1", "-0.75", "1024.0", "1.0e15",
    ])
    .to_string()
}

impl<'a> Cx<'a> {
    pub(super) fn new(rng: &'a mut Rng, sigs: &'a [Sig], shape: Shape, ret: Ty) -> Self {
        Cx {
            rng,
            sigs,
            shape,
            ret,
            locals: Vec::new(),
            features: 0,
            after_block: false,
            loops: 0,
            ids: 0,
        }
    }

    pub(super) fn next_id(&mut self) -> usize {
        self.ids += 1;
        self.ids
    }

    pub(super) fn ret_ty(&self) -> Ty {
        self.ret
    }

    /// Whether `ty` may be operated on (not only passed on) in this function.
    pub(super) fn ops_allowed(&self, ty: Ty) -> bool {
        ty != Ty::Float || self.shape == Shape::FloatLeaf
    }

    /// A type for a new local: a float only where one can be produced.
    pub(super) fn local_ty(&mut self) -> Ty {
        let float_ok = self.shape == Shape::FloatLeaf || self.has_float_source();
        match self.rng.below(10) {
            0..=4 => Ty::Int,
            5..=7 if float_ok => Ty::Float,
            _ => Ty::Bool,
        }
    }

    fn has_float_source(&self) -> bool {
        self.locals.iter().any(|l| l.ty == Ty::Float)
            || (self.shape != Shape::FloatLeaf && self.sigs.iter().any(|s| s.ret == Ty::Float))
    }

    fn var(&mut self, ty: Ty) -> Option<String> {
        let vs: Vec<&Local> = self.locals.iter().filter(|l| l.ty == ty).collect();
        if vs.is_empty() {
            return None;
        }
        Some(vs[self.rng.below(vs.len() as u64) as usize].name.clone())
    }

    pub(super) fn expr(&mut self, ty: Ty, d: u32) -> String {
        match ty {
            Ty::Int => self.int(d),
            Ty::Bool => self.boolean(d),
            Ty::Float if self.shape == Shape::FloatLeaf => self.float_ops(d),
            Ty::Float => self.float_passed(d),
            Ty::OptInt | Ty::OptBool => unreachable!("only a probe takes an optional"),
        }
    }

    fn int(&mut self, d: u32) -> String {
        if d == 0 || self.rng.pct(25) {
            return match self.var(Ty::Int) {
                Some(v) if self.rng.pct(70) => v,
                _ => int_lit(self.rng),
            };
        }
        match self.rng.below(100) {
            0..=29 => {
                let op = self.rng.pick(&["+", "-", "+", "-", "*"]);
                format!("({} {op} {})", self.int(d - 1), self.int(d - 1))
            }
            30..=39 => {
                self.features |= F_DIV;
                let div = self.divisor(d);
                format!("({} / {div})", self.int(d - 1))
            }
            40..=51 => {
                let m = if self.rng.pct(60) {
                    self.features |= F_REM_POW2;
                    self.rng.pick(&["2", "4", "8", "16"]).to_string()
                } else {
                    self.divisor(d)
                };
                format!("({} % {m})", self.int(d - 1))
            }
            52..=59 => {
                self.features |= F_NEG_INT;
                format!("-({})", self.int(d - 1))
            }
            60..=69 => {
                self.features |= F_ENUM_INT;
                let n = self.next_id();
                let scrut = if self.rng.pct(80) {
                    format!("new I({})", self.int(d - 1))
                } else {
                    "new IN()".to_string()
                };
                let arm = self.with_binding(&format!("x{n}"), Ty::Int, |cx| cx.int(d - 1));
                format!(
                    "match ({scrut}) {{ I(x{n}) => {arm}, IN() => {} }}",
                    self.int(d - 1)
                )
            }
            70..=89 if self.shape == Shape::Worker => self.call(Ty::Int, d),
            _ => self.int(d - 1),
        }
    }

    /// A nonzero literal most of the time; a computed one (which can be zero: a fault) otherwise.
    fn divisor(&mut self, d: u32) -> String {
        if self.rng.pct(92) {
            self.rng
                .pick(&["3", "7", "-1", "2", "-5", "10"])
                .to_string()
        } else {
            format!("({})", self.int(d - 1))
        }
    }

    fn boolean(&mut self, d: u32) -> String {
        if d == 0 || self.rng.pct(20) {
            return match self.var(Ty::Bool) {
                Some(v) if self.rng.pct(70) => v,
                _ => if self.rng.pct(50) { "true" } else { "false" }.to_string(),
            };
        }
        match self.rng.below(100) {
            0..=34 => {
                let t = if self.shape == Shape::FloatLeaf && self.rng.pct(40) {
                    Ty::Float
                } else {
                    Ty::Int
                };
                let op = self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]);
                format!("({} {op} {})", self.expr(t, d - 1), self.expr(t, d - 1))
            }
            35..=54 => {
                let op = self.rng.pick(&["&&", "||"]);
                format!("({} {op} {})", self.boolean(d - 1), self.boolean(d - 1))
            }
            55..=64 => format!("!({})", self.boolean(d - 1)),
            // Rare: the JIT declines a `bool` payload by design, and the decline takes the whole
            // graph with it. Kept for the VM legs' parity, not for the JIT.
            65..=67 => {
                self.features |= F_ENUM_BOOL;
                let n = self.next_id();
                let arm = self.with_binding(&format!("z{n}"), Ty::Bool, |cx| cx.boolean(d - 1));
                format!(
                    "match (new B({})) {{ B(z{n}) => {arm}, BN() => false }}",
                    self.boolean(d - 1)
                )
            }
            75..=89 if self.shape == Shape::Worker => self.call(Ty::Bool, d),
            _ => self.boolean(d - 1),
        }
    }

    fn float_ops(&mut self, d: u32) -> String {
        if d == 0 || self.rng.pct(25) {
            return match self.var(Ty::Float) {
                Some(v) if self.rng.pct(70) => v,
                _ => float_lit(self.rng),
            };
        }
        match self.rng.below(100) {
            0..=39 => {
                let op = self.rng.pick(&["+", "-", "*"]);
                format!("({} {op} {})", self.float_ops(d - 1), self.float_ops(d - 1))
            }
            40..=49 => {
                let div = self.rng.pick(&["2.0", "-4.0", "0.5", "3.0"]);
                format!("({} / {div})", self.float_ops(d - 1))
            }
            50..=64 => {
                self.features |= F_NEG_FLOAT;
                format!("-({})", self.float_ops(d - 1))
            }
            65..=74 => format!("({} as float)", self.int(d - 1)),
            // Rare for the same reason as the `bool` payload above.
            75..=77 => {
                self.features |= F_ENUM_FLOAT;
                let n = self.next_id();
                let arm = self.with_binding(&format!("y{n}"), Ty::Float, |cx| cx.float_ops(d - 1));
                format!(
                    "match (new F({})) {{ F(y{n}) => {arm}, FN() => {} }}",
                    self.float_ops(d - 1),
                    float_lit(self.rng)
                )
            }
            _ => self.float_ops(d - 1),
        }
    }

    /// A float outside a leaf: a variable or a float call result. A float LITERAL is a float op to
    /// the JIT (`collect_unboxed`: a float `Const` and a `Call` in one function are declined), so it
    /// is the last resort, used only when neither exists.
    fn float_passed(&mut self, d: u32) -> String {
        let can_call = d > 0 && self.sigs.iter().any(|s| s.ret == Ty::Float);
        let var = self.var(Ty::Float);
        if can_call && (var.is_none() || self.rng.pct(45)) {
            if self.shape == Shape::FloatRelay {
                self.features |= F_FLOAT_RELAY;
            }
            return self.call(Ty::Float, d);
        }
        var.unwrap_or_else(|| float_lit(self.rng))
    }

    fn call(&mut self, ret: Ty, d: u32) -> String {
        // A callee that needs a float argument when no float variable exists and the depth leaves
        // no room for a float call would get a float LITERAL: a float op next to the call.
        let no_float = d < 2 && self.var(Ty::Float).is_none() && self.shape != Shape::FloatLeaf;
        let cands: Vec<usize> = (0..self.sigs.len())
            .filter(|&i| self.sigs[i].ret == ret)
            .filter(|&i| !(no_float && self.sigs[i].params.contains(&Ty::Float)))
            .filter(|&i| {
                self.loops == 0 || !matches!(self.sigs[i].shape, Shape::Worker | Shape::FloatRelay)
            })
            .collect();
        if cands.is_empty() || d == 0 {
            return self.expr(ret, 0);
        }
        let i = cands[self.rng.below(cands.len() as u64) as usize];
        let (name, params, shape) = (
            self.sigs[i].name.clone(),
            self.sigs[i].params.clone(),
            self.sigs[i].shape,
        );
        self.features |= F_CALL;
        let args: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(k, t)| self.arg(shape, k, *t, d))
            .collect();
        format!("{name}({})", args.join(", "))
    }

    fn arg(&mut self, callee: Shape, k: usize, t: Ty, d: u32) -> String {
        if callee == Shape::Spin && k == 0 {
            // The count-down bound: small, or certain to overflow before the call (3..9 × 2^62).
            let e = self.int(d.saturating_sub(1).min(1));
            if self.rng.pct(5) {
                self.features |= F_OVERFLOW_ARG;
                let v = self.var(Ty::Int).unwrap_or_else(|| "p0".into());
                return format!("((({e}) + {v}) % 4 + 6) * 4611686018427387904");
            }
            return format!("({e}) % 24");
        }
        if t == Ty::Float {
            self.features |= F_FLOAT_ARG;
            return self.float_passed(d - 1);
        }
        self.expr(t, d - 1)
    }

    /// Generate with `name: ty` in scope (a `match` arm binding), then drop it.
    fn with_binding(&mut self, name: &str, ty: Ty, f: impl FnOnce(&mut Self) -> String) -> String {
        self.locals.push(Local {
            name: name.to_string(),
            ty,
            assignable: false,
        });
        let s = f(self);
        self.locals.pop();
        s
    }
}
