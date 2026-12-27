//! Seeded program generator for the JIT vs `--no-jit` differential DEC-646 owes (2026-12-09).
//!
//! Every program it writes is well typed and terminates on the VM: loops are bounded by a literal,
//! by `e % 24`, or (on purpose) by an integer-overflow fault. It is shaped around the unboxed JIT's
//! documented declines so that most functions actually COMPILE (a declined graph agrees trivially):
//! float arithmetic lives in leaf functions with no calls, and callers only pass floats on. The
//! shapes the 2026-12-09 deep review found broken are reachable on purpose: float negation, a float
//! call result passed into the next call, enum payloads of every scalar kind, `% 2^m` on a block-
//! reused slot, an overflowed argument passed to a count-down loop, and accumulators whose loop ends
//! only by an overflow fault. Std-only: its own xorshift PRNG, no crate (Cargo.toml policy).

mod expr;
mod probes;
mod stmt;

/// xorshift64*: deterministic per seed, which is all a reproducible test needs.
pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pct(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
    pub(super) fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ty {
    Int,
    Float,
    Bool,
    /// Parameters of the optional probe only: no expression has one of these types.
    OptInt,
    OptBool,
}

impl Ty {
    fn name(self) -> &'static str {
        match self {
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Bool => "bool",
            Ty::OptInt => "int?",
            Ty::OptBool => "bool?",
        }
    }
}

/// What a function may do. The split follows the unboxed JIT's v1 limits, not the language's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shape {
    /// Int and bool arithmetic, loops, calls; floats only passed on (never operated on).
    Worker,
    /// Float arithmetic and int arithmetic, no calls (the float subset is leaf-only).
    FloatLeaf,
    /// Returns a float made only of calls: `g(g(y, a), a)`.
    FloatRelay,
    /// `sN(int n, int a)` counts `n` down to zero: a loop bounded by its argument.
    Spin,
    /// A fixed skeleton aimed at one fixed defect (`probes.rs`); never called by another function.
    Probe(Probe),
}

/// The defect a probe function aims at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Probe {
    /// JIT-RANGEACC-GUARD-ANY-CMP: the accumulator elision read any loop comparison as `<`.
    Accum,
    /// JIT-MOD-BAND-SLOT-REUSE: `% 2^m` proven by a dead block local's initializer.
    Reuse,
    /// JIT-FLOAT-ARITH-UNKNOWN-OPERAND: float arithmetic on an operand a `match` left unproven.
    FloatMatch,
    /// JIT-ENUM-PAYLOAD-AS-INT: a bare `float` or `bool` param as a payload was proven `int`.
    Payload,
    /// PERF-LOSS-COALESCEOR: a comparison with `null` is a constant in native code, which no `null` may
    /// enter.
    Optional,
    /// PERF-COLLECTION-CONST-JIT: a constant map or list is a table compiled code reads by address.
    Table,
}

const PROBES: &[Probe] = &[
    Probe::Accum,
    Probe::Reuse,
    Probe::FloatMatch,
    Probe::Payload,
    Probe::Optional,
    Probe::Table,
];

/// The share of programs that end with one probe function: 15 % for each of [`PROBES`].
const PROBE_PCT: u64 = 15 * PROBES.len() as u64;

pub(super) struct Sig {
    pub(super) name: String,
    pub(super) params: Vec<Ty>,
    pub(super) ret: Ty,
    pub(super) shape: Shape,
}

/// Shapes the program contains, tallied per JIT-compiled function by the harness.
/// `(name, gated)`: an ungated feature is reported only. The unboxed JIT declines a `float` or
/// `bool` enum payload by design (its enum emit admits only `int`), so those can never compile.
pub(super) const FEATURES: &[(&str, bool)] = &[
    ("float neg", true),
    ("int neg", true),
    ("% by a power of two", true),
    ("local after a closed block (slot reuse)", true),
    ("float passed into a call", true),
    ("float relay (call result into call)", true),
    ("int enum payload", true),
    ("float enum payload", false),
    ("bool enum payload", false),
    ("overflow-certain argument to a count-down loop", true),
    ("loop ended only by an overflow fault", true),
    ("int division", true),
    ("call", true),
    ("range-accumulator loop", true),
    ("float arithmetic on an operand no operator proves", true),
    ("comparison with null", true),
    ("read of a constant map or list", true),
];
pub(super) const F_NEG_FLOAT: u32 = 1 << 0;
pub(super) const F_NEG_INT: u32 = 1 << 1;
pub(super) const F_REM_POW2: u32 = 1 << 2;
pub(super) const F_SLOT_REUSE: u32 = 1 << 3;
pub(super) const F_FLOAT_ARG: u32 = 1 << 4;
pub(super) const F_FLOAT_RELAY: u32 = 1 << 5;
pub(super) const F_ENUM_INT: u32 = 1 << 6;
pub(super) const F_ENUM_FLOAT: u32 = 1 << 7;
pub(super) const F_ENUM_BOOL: u32 = 1 << 8;
pub(super) const F_OVERFLOW_ARG: u32 = 1 << 9;
pub(super) const F_FAULT_LOOP: u32 = 1 << 10;
pub(super) const F_DIV: u32 = 1 << 11;
pub(super) const F_CALL: u32 = 1 << 12;
pub(super) const F_RANGE_ACC: u32 = 1 << 13;
pub(super) const F_FLOAT_UNPROVEN: u32 = 1 << 14;
pub(super) const F_NULL_TEST: u32 = 1 << 15;
pub(super) const F_CONST_TABLE: u32 = 1 << 16;

pub(super) struct Generated {
    pub(super) src: String,
    /// Each generated function's name and the features its body uses. Its driver is `drive<name>`.
    pub(super) fns: Vec<(String, u32)>,
}

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                    import Core.Output;\nimport Core.Map;\n\
                    enum EI { I(int v), IN }\nenum EF { F(float v), FN }\nenum EB { B(bool v), BN }\n\
                    function orElse(int? n, int k): int { return n ?? k; }\n\
                    class Tab {\n\
                    public const Map<int, int> NEAR = [2 => 7, 0 => -4, 1 => 9];\n\
                    public const Map<int, int> GAPS = [-3 => 1, 0 => 2, 5 => 3, 1000 => 4, 16 => 5];\n\
                    public const Map<int, float> REALS = [0 => 0.5, 7 => -2.25];\n\
                    public const Map<bool, int> SIDES = [true => 3, false => 8];\n\
                    public const List<int> ITEMS = [6, 5, 4];\n\
                    public const List<string> KEYS = [\"a\", \"name3\", \"a name too long for a slot 1\"];\n\
                    public const Map<string, int> NAMES = [\"a\" => 3, \"name1\" => -5, \"name3\" => 7, \
                    \"a name too long for a slot 1\" => 11];\n}\n\
                    function known(int k): bool { return Map.has(Tab.GAPS, k); }\n";

/// One program for `seed`.
pub(super) fn program(seed: u64) -> Generated {
    let rng = &mut Rng::new(seed);
    let mut sigs: Vec<Sig> = Vec::new();
    let mut src = String::from(HEAD);
    let mut fns = Vec::new();
    let count = 3 + rng.below(5) as usize;
    for i in 0..count {
        let shape = pick_shape(rng, &sigs, i);
        let sig = signature(rng, shape, i);
        let (text, features) = stmt::function(rng, &sigs, &sig);
        src.push_str(&text);
        fns.push((sig.name.clone(), features));
        sigs.push(sig);
    }
    // Appended after the random functions, so none of them calls it.
    if rng.pct(PROBE_PCT) {
        let probe = rng.pick(PROBES);
        let (params, ret) = probes::signature(probe, rng);
        let (body, features) = probes::body(probe, &params, rng);
        let name = format!("probe{count}");
        let decl: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(k, t)| format!("{} p{k}", t.name()))
            .collect();
        src.push_str(&format!(
            "function {name}({}): {} {{\n{body}}}\n",
            decl.join(", "),
            ret.name()
        ));
        fns.push((name.clone(), features));
        sigs.push(Sig {
            name,
            params,
            ret,
            shape: Shape::Probe(probe),
        });
    }
    // One driver per function, three calls each: a loopless function is compiled only on its second
    // call (`JIT_HOTNESS_THRESHOLD`). The harness runs each driver as its own entry, so one function's
    // fault hides no other; `main` runs them all for the tree-walker comparison.
    for sig in &sigs {
        src.push_str(&format!("function drive{}(): void {{\n", sig.name));
        for _ in 0..3 {
            let args: Vec<String> = sig
                .params
                .iter()
                .enumerate()
                .map(|(k, t)| main_arg(rng, sig, k, *t))
                .collect();
            src.push_str(&format!(
                "  Output.printLine(\"{{{}({})}}\");\n",
                sig.name,
                args.join(", ")
            ));
        }
        src.push_str("}\n");
    }
    src.push_str("#[Entry(kind: EntryKind.Cli)] function main(): void {\n");
    for sig in &sigs {
        src.push_str(&format!("  drive{}();\n", sig.name));
    }
    src.push_str("}\n");
    Generated { src, fns }
}

fn pick_shape(rng: &mut Rng, sigs: &[Sig], i: usize) -> Shape {
    let has_float = sigs.iter().any(|s| s.ret == Ty::Float);
    if i == 0 {
        return if rng.pct(50) {
            Shape::FloatLeaf
        } else {
            Shape::Spin
        };
    }
    match rng.below(10) {
        0..=1 => Shape::FloatLeaf,
        2 if has_float => Shape::FloatRelay,
        3 => Shape::Spin,
        _ => Shape::Worker,
    }
}

fn signature(rng: &mut Rng, shape: Shape, i: usize) -> Sig {
    let (params, ret) = match shape {
        Shape::Spin => (vec![Ty::Int, Ty::Int], Ty::Int),
        Shape::FloatRelay => (vec![Ty::Float, Ty::Int], Ty::Float),
        Shape::FloatLeaf => {
            let mut p = vec![Ty::Float];
            for _ in 0..rng.below(3) {
                p.push(rng.pick(&[Ty::Float, Ty::Int, Ty::Bool]));
            }
            (p, Ty::Float)
        }
        Shape::Probe(_) => unreachable!("a probe's signature comes from probes.rs"),
        Shape::Worker => {
            // A float param gives the worker a float to pass on without a float literal (a float
            // `Const` next to a `Call` declines the whole function).
            let mut p = vec![Ty::Int];
            if rng.pct(50) {
                p.push(Ty::Float);
            }
            for _ in 0..rng.below(3) {
                p.push(rng.pick(&[Ty::Int, Ty::Float, Ty::Bool]));
            }
            (p, if rng.pct(80) { Ty::Int } else { Ty::Bool })
        }
    };
    let prefix = match shape {
        Shape::Spin => "s",
        Shape::FloatLeaf => "fl",
        Shape::FloatRelay => "fr",
        Shape::Worker => "w",
        Shape::Probe(_) => "probe",
    };
    Sig {
        name: format!("{prefix}{i}"),
        params,
        ret,
        shape,
    }
}

/// A literal argument for `main`'s calls. A Spin's count stays small: its loop is bounded only by it.
fn main_arg(rng: &mut Rng, sig: &Sig, k: usize, t: Ty) -> String {
    match t {
        Ty::Int if sig.shape == Shape::Spin && k == 0 => rng.below(20).to_string(),
        // A probe's loop bound or `% 2^m` dividend: small, so `p0 - c` is often negative.
        Ty::Int if matches!(sig.shape, Shape::Probe(Probe::Accum | Probe::Reuse)) && k == 0 => {
            rng.below(20).to_string()
        }
        Ty::Int => expr::int_lit(rng),
        Ty::Float => expr::float_lit(rng),
        Ty::Bool => if rng.pct(50) { "true" } else { "false" }.to_string(),
        Ty::OptInt | Ty::OptBool if rng.pct(30) => "null".to_string(),
        Ty::OptInt => main_arg(rng, sig, k, Ty::Int),
        Ty::OptBool => main_arg(rng, sig, k, Ty::Bool),
    }
}
