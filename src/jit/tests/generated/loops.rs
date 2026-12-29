//! Seeded functions of one counted loop with inner loops and `if`s over plain numbers and lists of numbers:
//! what the interval analysis (`src/jit/range_acc`) reads to drop overflow and bounds checks. A check it
//! drops wrongly shows as another number, or as a missing fault. Locals carry values from round to round,
//! inner loops run no round, some rounds or start near their end, their counters are read afterwards and
//! may live outside, elements may come from the caller, and constants are small or huge. `PHORJ_JIT_GEN_N`
//! and `PHORJ_JIT_GEN_SEED` apply as in the parent module.

use super::program::Rng;

const SMALL: [&str; 7] = ["0", "1", "2", "3", "4", "8", "31"];
const HUGE: [&str; 5] = [
    "1000",
    "1024",
    "1099511627776",
    "4611686018427387905",
    "9223372036854775807",
];

struct Gen {
    rng: Rng,
    names: usize,
    /// Counters of inner loops that are declared before the outer loop.
    before: String,
}

impl Gen {
    fn one_in(&mut self, n: u64) -> bool {
        self.rng.below(n) == 0
    }

    fn name(&mut self, kind: char) -> String {
        self.names += 1;
        format!("{kind}{}", self.names)
    }

    fn local(&mut self, vars: &[String]) -> String {
        vars[self.rng.below(vars.len() as u64) as usize].clone()
    }

    fn number(&mut self) -> &'static str {
        if self.one_in(4) {
            self.rng.pick(&HUGE)
        } else {
            self.rng.pick(&SMALL)
        }
    }

    fn expr(&mut self, vars: &[String], depth: usize) -> String {
        let pick = if depth == 0 {
            self.rng.below(5)
        } else {
            self.rng.below(12)
        };
        match pick {
            0..=3 => self.local(vars),
            4 => self.number().to_string(),
            5 => format!("xs[{}]", self.local(vars)),
            6 => format!("xs[({}) % 4]", self.expr(vars, depth - 1)),
            7..=9 => {
                let by = self
                    .rng
                    .pick(&["4", "4", "8", "5", "1024", "9223372036854775807"]);
                format!("({}) % {by}", self.expr(vars, depth - 1))
            }
            _ => {
                let op = self
                    .rng
                    .pick(&["+", "+", "-", "*", "&", "&", "|", "^", "<<", ">>"]);
                format!(
                    "({} {op} {})",
                    self.expr(vars, depth - 1),
                    self.expr(vars, depth - 1)
                )
            }
        }
    }

    fn inner_loop(&mut self, vars: &mut Vec<String>, writes: &[String]) -> String {
        let j = self.name('j');
        let (start, end) = self.rng.pick(&[
            ("0", "3"),
            ("0", "4"),
            ("0", "List.length(xs)"),
            ("2", "4"),
            ("5", "3"),
            ("34359738365", "34359738368"),
            ("4611686018427387900", "4611686018427387904"),
        ]);
        let mut inside = vars.clone();
        inside.push(j.clone());
        let body = self.block(&inside, writes, 1);
        let step = if self.one_in(8) {
            format!("c = c + 1; if (c % 2 == 0) {{ {j} = {j} + 1; }}")
        } else {
            format!("{j} = {j} + 1;")
        };
        let declared = format!("mutable int {j} = {start};\n");
        vars.push(j.clone());
        let head = if self.one_in(3) {
            self.before.push_str(&declared);
            String::new()
        } else {
            declared
        };
        format!("{head}while ({j} < {end}) {{\n{body}{step}\n}}\n")
    }

    /// Some statements at `level`: 0 in the outer loop, 1 in an inner one, 2 in an `if`.
    fn block(&mut self, vars: &[String], writes: &[String], level: usize) -> String {
        let (mut vars, mut writes) = (vars.to_vec(), writes.to_vec());
        let mut out = String::new();
        for _ in 0..1 + self.rng.below(4) {
            out += &match self.rng.below(10) {
                0..=2 => format!("s = s + {};\n", self.expr(&vars, 2)),
                3..=5 => format!("{} = {};\n", self.local(&writes), self.expr(&vars, 2)),
                6 => {
                    let (z, e) = (self.name('z'), self.expr(&vars, 2));
                    vars.push(z.clone());
                    writes.push(z.clone());
                    format!("mutable int {z} = {e};\n")
                }
                7 if level < 2 => {
                    let (a, b) = (self.local(&vars), self.rng.pick(&SMALL));
                    format!("if ({a} > {b}) {{\n{}}}\n", self.block(&vars, &writes, 2))
                }
                8 | 9 if level == 0 => self.inner_loop(&mut vars, &writes),
                _ => format!("s = s + {};\n", self.expr(&vars, 1)),
            };
        }
        out
    }
}

/// The program of `seed`.
fn program(seed: u64) -> String {
    let mut gen = Gen {
        rng: Rng::new(seed),
        names: 0,
        before: String::new(),
    };
    let vars = ["s", "x", "y", "i", "n"].map(String::from);
    let body = gen.block(&vars, &["x".to_string(), "y".to_string()], 0);
    let xs = gen.rng.pick(&[
        "1, 2, 3, 4",
        "3, 0, 2, 1",
        "5, 1, 9",
        "n, 2, 3, 1",
        "0, n, 1, 4611686018427387904",
    ]);
    let attribute = if gen.one_in(3) {
        "#[UncheckedOverflow] "
    } else {
        ""
    };
    let (x, y, i) = (gen.rng.below(4), gen.rng.below(3), gen.rng.below(2) * 2);
    let end = gen.rng.pick(&["n", "n", "20"]);
    let arg = gen.rng.pick(&["3", "20", "200"]);
    format!(
        "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
         import Core.List;\nimport Core.Runtime.UncheckedOverflow;\n\
         {attribute}function work(int n): int {{\nList<int> xs = [{xs}];\nmutable int c = 0;\n{}\
         mutable int s = 0;\nmutable int x = {x};\nmutable int y = {y};\nmutable int i = {i};\n\
         while (i < {end}) {{\n{body}i = i + 1;\n}}\nreturn s;\n}}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{work({arg})}}\"); }}\n",
        gen.before
    )
}

#[test]
fn a_dropped_check_is_never_missed_in_generated_loops() {
    let count = super::env_u64("PHORJ_JIT_GEN_N", super::DEFAULT_N) * 8;
    let first = super::env_u64("PHORJ_JIT_GEN_SEED", super::FIRST_SEED);
    let (mut native, mut faulted, mut proven) = (0, 0, 0);
    for seed in first..first + count {
        let src = program(seed);
        let compiled = super::super::compile_source(&src);
        let said = |vm: crate::vm::Vm| vm.run().map_err(|e| e.to_string());
        let vm = said(crate::vm::Vm::new(&compiled));
        let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
        let jit = said(crate::vm::Vm::new(&compiled).with_jit(cache));
        assert_eq!(jit, vm, "seed {seed}: with the JIT and without it\n{src}");
        let work = super::super::func_index(&compiled, "work");
        native += u64::from(crate::jit::Compiled::compile_unboxed(&compiled, work).is_ok());
        let func = &compiled.functions[work];
        let base = crate::jit::range_proven_ops(func, None);
        proven += u64::from(crate::jit::accumulator_elision(func, &base).is_some());
        faulted += u64::from(vm.is_err());
    }
    eprintln!("jit-gen loops: {count} programs, {native} native, {proven} with dropped checks, {faulted} faulted");
    assert!(
        native * 10 >= count * 9 && proven * 10 >= count && faulted * 10 >= count,
        "{native} of {count} programs are native, {proven} drop checks, {faulted} fault: too few prove anything"
    );
}
