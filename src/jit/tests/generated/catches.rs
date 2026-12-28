//! Seeded functions of nested `try`, `catch` and `finally`, loops with `break` and `continue`, early
//! returns, and throws of new exceptions, of held ones, of `this` and out of calls, over strings, lists
//! and exceptions that live inside and outside the `try`. A throw can leave from any of them, so the
//! `catch` must find each local as it is at that moment. Each program runs on the tree-walker, the VM and
//! the VM with the JIT. `PHORJ_JIT_GEN_N` and `PHORJ_JIT_GEN_SEED` apply as in the parent module.

use super::program::Rng;

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
    import Core.String;\nimport Core.List;\nimport Core.Error;\n\
    class NumError implements Error { constructor(public string message, public int n) {}\n\
      function raise(): int throws NumError { if (String.length(this.message) % 2 == 0) { throw this; } return this.n; }\n\
      function own(int k): int throws NumError { NumError x = this; string m = this.message;\n\
        if (k % 5 == 1) { throw new NumError(m, k); } return String.length(m) + String.length(x.message); } }\n\
    function chk(int n): int throws NumError { if (n % 3 == 0) { throw new NumError(\"bad\", n); } return n; }\n\
    function nam(int n): string throws NumError { if (n % 4 == 0) { throw new NumError(\"name\", n); } return \"x{n}\"; }\n\
    function put(string s, int n): int throws NumError { try { if (n == 2) { return 9; } int r = String.length(s); return r + chk(n); }\n\
      catch (NumError e) { if (n % 2 == 0) { throw e; } return e.n; } }\n\
    function bench(int k): int { mutable int acc = 0; mutable int i = 0;\n\
      while (i < k) { try { acc = (acc * 7 + f(i, i % 5)) % 1000003; }\n\
        catch (NumError e) { acc = acc + e.n + String.length(e.message); } i = i + 1; } return acc; }\n\
    #[Entry(kind: EntryKind.Cli)] function main(): void { discard List.length([1]); Output.printLine(\"{bench(1)} {bench(7)} {bench(90)}\"); }\n";

/// The locals a statement can name, and where it stands.
#[derive(Clone, Default)]
struct Scope {
    strings: Vec<String>,
    lists: Vec<String>,
    errors: Vec<String>,
    in_loop: bool,
    in_try: bool,
}

struct Gen {
    rng: Rng,
    names: usize,
}

impl Gen {
    fn below(&mut self, n: usize) -> usize {
        self.rng.below(n as u64) as usize
    }

    fn pick(&mut self, from: &[String]) -> String {
        let at = self.below(from.len());
        from[at].clone()
    }

    fn name(&mut self, kind: char) -> String {
        self.names += 1;
        format!("{kind}{}", self.names)
    }

    /// A call that throws for some rounds; outside a `try` the function passes the exception on.
    fn throwing(&mut self, callee: &str, s: &Scope) -> String {
        let pass = if s.in_try { "" } else { "?" };
        format!("{callee}(i + {}){pass}", self.below(4))
    }

    fn int(&mut self, s: &Scope) -> String {
        let mut from: Vec<String> = ["i", "a0", "acc % 97", "3", "8"].map(String::from).into();
        from.extend(s.lists.iter().map(|v| format!("List.length({v})")));
        from.extend(s.strings.iter().map(|v| format!("String.length({v})")));
        for v in &s.errors {
            from.push(format!("{v}.n"));
            from.push(format!("String.length({v}.message)"));
        }
        self.pick(&from)
    }

    fn string(&mut self, s: &Scope) -> String {
        match self.below(4) {
            0 => "\"bc\"".to_string(),
            1 => "\"longer text than twenty-two bytes\"".to_string(),
            2 => format!("\"k{{{}}}\"", self.int(s)),
            _ => self.throwing("nam", s),
        }
    }

    fn cond(&mut self, s: &Scope) -> String {
        let (e, a, m, r) = (self.int(s), self.below(5), 2 + self.below(3), self.below(2));
        format!("({e} + {a}) % {m} == {r}")
    }

    fn error(&mut self, s: &Scope) -> String {
        let text = ["m", "mes", "message"][self.below(3)];
        format!("new NumError(\"{text}\", {})", self.int(s))
    }

    fn block(&mut self, s: &Scope, depth: usize, most: usize) -> String {
        let mut s = s.clone();
        let count = 1 + self.below(most);
        (0..count).map(|_| self.statement(&mut s, depth)).collect()
    }

    fn statement(&mut self, s: &mut Scope, depth: usize) -> String {
        let pick = self.below(if depth > 0 { 23 } else { 14 });
        match pick {
            0 => {
                let (v, e) = (self.name('s'), self.string(s));
                s.strings.push(v.clone());
                format!("mutable string {v} = {e};\n")
            }
            1 => {
                let (v, e) = (self.name('t'), self.int(s));
                s.lists.push(v.clone());
                if self.below(3) == 0 {
                    return format!("mutable List<int> {v} = new List<int>();\n");
                }
                format!("mutable List<int> {v} = [{e}, 5];\n")
            }
            2 => {
                let (v, e) = (self.name('x'), self.error(s));
                s.errors.push(v.clone());
                format!("NumError {v} = {e};\n")
            }
            3..=5 if !s.strings.is_empty() => {
                let (v, e) = (self.pick(&s.strings), self.string(s));
                match self.below(4) {
                    0 => format!("{v} = {e};\n"),
                    1 => format!("{v} = {v} + {e};\n"),
                    2 => format!("{v} = {v} + \"q\" + {e};\n"),
                    _ => format!("{v} = {v} + \"p{{i}}\" + {e} + \"r\";\n"),
                }
            }
            6 if !s.lists.is_empty() => {
                let (v, e) = (self.pick(&s.lists), self.int(s));
                match self.below(4) {
                    0 => format!("{v} = [{e}, {e}];\n"),
                    1 => format!("{v} = new List<int>();\n"),
                    2 => format!("{v} = List.append({v}, {e});\n"),
                    _ => format!("{v} = List.append({v}, {});\n", self.throwing("chk", s)),
                }
            }
            7 => format!("acc = acc + {};\n", self.throwing("chk", s)),
            8 => {
                let held = !s.errors.is_empty() && self.below(4) == 0;
                let thrown = if held {
                    self.pick(&s.errors)
                } else {
                    self.error(s)
                };
                format!("if ({}) {{ throw {thrown}; }}\n", self.cond(s))
            }
            9 => format!(
                "if ({}) {{ return acc + {}; }}\n",
                self.cond(s),
                self.int(s)
            ),
            10 | 11 if s.in_loop => {
                let way = ["break", "continue"][self.below(2)];
                format!("if ({}) {{ {way}; }}\n", self.cond(s))
            }
            12 if s.in_try => {
                let n = self.int(s);
                match self.below(3) {
                    0 => format!("acc = acc + new NumError(\"mm{{i}}\", {n}).own(i);\n"),
                    1 => format!("acc = acc + new NumError(\"mm{{i}}\", {n}).raise();\n"),
                    _ => format!("acc = acc + put({}, i);\n", self.string(s)),
                }
            }
            14..=18 => self.try_statement(s, depth),
            19 | 20 => {
                let (j, most) = (self.name('j'), 2 + self.below(4));
                let mut inside = s.clone();
                inside.in_loop = true;
                let body = self.block(&inside, depth - 1, 4);
                format!("mutable int {j} = 0;\nwhile ({j} < {most}) {{\n{j} = {j} + 1;\n{body}}}\n")
            }
            21 | 22 => {
                let c = self.cond(s);
                let (a, b) = (self.block(s, depth - 1, 3), self.block(s, depth - 1, 2));
                format!("if ({c}) {{\n{a}}} else {{\n{b}}}\n")
            }
            _ => format!("acc = acc * 3 % 1000003 + {};\n", self.int(s)),
        }
    }

    fn try_statement(&mut self, s: &Scope, depth: usize) -> String {
        let mut inside = s.clone();
        inside.in_try = true;
        let body = self.block(&inside, depth - 1, 4);
        // The checker wants something in the `try` that can throw.
        let sure = format!("acc = acc + {};\n", self.throwing("chk", &inside));
        let body = if self.below(2) == 0 {
            sure + &body
        } else {
            body + &sure
        };
        let e = self.name('e');
        let mut caught = s.clone();
        caught.errors.push(e.clone());
        let handler = self.block(&caught, depth - 1, 3);
        let last = if self.below(5) == 0 {
            format!(" finally {{ acc = acc + {}; }}", self.int(s))
        } else {
            String::new()
        };
        format!("try {{\n{body}}} catch (NumError {e}) {{\nacc = acc + {e}.n;\n{handler}}}{last}\n")
    }
}

/// The program of `seed`.
fn program(seed: u64) -> String {
    let mut gen = Gen {
        rng: Rng::new(seed),
        names: 0,
    };
    let body: String = (0..2)
        .map(|_| gen.block(&Scope::default(), 3, 4))
        .collect::<Vec<_>>()
        .join("");
    format!(
        "{HEAD}function f(int i, int a0): int throws NumError {{ mutable int acc = chk(1)?;\n{{\n{body}}}\nreturn acc; }}\n"
    )
}

#[test]
fn a_catch_finds_every_local_as_the_throw_left_it_in_generated_programs() {
    let count = super::env_u64("PHORJ_JIT_GEN_N", super::DEFAULT_N) * 2;
    let first = super::env_u64("PHORJ_JIT_GEN_SEED", super::FIRST_SEED);
    let mut native = 0;
    for seed in first..first + count {
        let src = program(seed);
        super::copies::agreed(&src);
        let compiled = super::super::compile_source(&src);
        let bench = super::super::func_index(&compiled, "bench");
        native += u64::from(crate::jit::Compiled::compile_unboxed(&compiled, bench).is_ok());
    }
    assert!(
        native * 3 >= count,
        "only {native} of {count} programs ran natively: the rest prove nothing"
    );
}
