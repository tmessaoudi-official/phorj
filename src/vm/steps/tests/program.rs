//! The program of a seed: functions over locals of many types in a random order, so that every kind of value lies beside
//! every other. It ends: loops have few rounds, a function only calls those before it, texts do not grow in loops.

use super::expr::Ty;

/// xorshift64*.
pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
    pub(super) fn pct(&mut self, p: usize) -> bool {
        self.below(100) < p
    }
    pub(super) fn of<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len())]
    }
}

pub(super) struct Local {
    pub(super) name: String,
    pub(super) ty: Ty,
    changes: bool,
}

pub(super) struct Gen {
    pub(super) rng: Rng,
    pub(super) locals: Vec<Local>,
    pub(super) fns: Vec<(String, Vec<Ty>, Ty)>,
    /// The local that was read last: the one behind it is likely the next.
    pub(super) last: usize,
    src: String,
    names: usize,
    loops: usize,
    /// What the function gives; `main` gives nothing.
    ret: Option<Ty>,
    /// In a `finally`, which nothing may leave.
    last_part: bool,
}

const HEAD: &str = include_str!("head.txt");

impl Gen {
    fn line(&mut self, text: &str) {
        self.src.push_str(text);
        self.src.push('\n');
    }

    pub(super) fn name(&mut self, of: &str) -> String {
        self.names += 1;
        format!("{of}{}", self.names)
    }

    fn declare(&mut self, changes: bool) {
        let ty = self.rng.of(Ty::ALL);
        let value = self.expr(ty, 2);
        let name = self.name("v");
        let word = if changes { "mutable " } else { "" };
        self.line(&format!("{word}{} {name} = {value};", ty.name()));
        self.locals.push(Local { name, ty, changes });
    }

    /// `body` in braces; its locals end with it.
    fn block(&mut self, head: &str, size: usize) {
        self.line(&format!("{head} {{"));
        let outside = self.locals.len();
        self.body(size);
        self.locals.truncate(outside);
        self.line("}");
    }

    fn body(&mut self, size: usize) {
        for _ in 0..1 + self.rng.below(size) {
            self.statement(size);
        }
    }

    fn statement(&mut self, size: usize) {
        match self.rng.below(if size > 1 { 21 } else { 11 }) {
            0..=2 => {
                let changes = self.rng.pct(60);
                self.declare(changes);
            }
            3..=5 => self.assign(),
            6 | 7 => {
                let text = self.expr(Ty::Text, 2);
                self.line(&format!("Output.printLine({text});"));
            }
            8 => {
                let node = self.expr(Ty::Node, 0);
                let write = match self.rng.below(4) {
                    0 => format!("{node}.n = {};", self.expr(Ty::Int, 1)),
                    1 => format!("{node}.b = {};", self.expr(Ty::Bool, 1)),
                    2 => format!("{node}.s = \"new\";"),
                    _ => format!("{node}.put({});", self.expr(Ty::Int, 1)),
                };
                // Only of an object that has a name.
                if !node.starts_with("new") {
                    self.line(&write);
                }
            }
            9 | 10 => {
                let ty = self.rng.of(Ty::ALL);
                let value = self.expr(ty, 2);
                self.line(&format!("discard Debug.dump({value});"));
            }
            11 | 12 => {
                let test = self.expr(Ty::Bool, 2);
                self.block(&format!("if ({test})"), size / 2);
                if self.rng.pct(50) {
                    self.block("else", size / 2);
                }
            }
            13 => {
                let (i, rounds) = (self.name("i"), 1 + self.rng.below(5));
                self.line(&format!("mutable int {i} = 0;"));
                self.local(&i, Ty::Int);
                self.line(&format!("while ({i} < {rounds}) {{"));
                self.line(&format!("{i} = {i} + 1;"));
                self.looped(size / 2);
                self.line("}");
            }
            16 | 17 => self.leave(),
            18 => {
                self.block("try", size / 2);
                self.finally(size / 2, false);
            }
            20 => {
                self.line("try {");
                self.block("try", size / 2);
                self.finally(size / 2, true);
                self.line("}");
                let e = self.name("e");
                self.block(&format!("catch (TrialError {e})"), size / 2);
            }
            14 | 19 => {
                let xs = match self.rng.below(3) {
                    0 => format!("0..{}", 1 + self.rng.below(5)),
                    _ => self.expr(Ty::Ints, 1),
                };
                let x = self.name("x");
                self.line(&format!("for (int {x} in {xs}) {{"));
                let outside = self.locals.len();
                self.local(&x, Ty::Int);
                self.looped(size / 2);
                self.locals.truncate(outside);
                self.line("}");
            }
            _ => {
                let (o, x) = (self.expr(Ty::Opt, 1), self.name("x"));
                self.line(&format!("if (var {x} = {o}) {{"));
                let outside = self.locals.len();
                self.local(&x, Ty::Int);
                self.body(size / 2);
                self.locals.truncate(outside);
                self.line("}");
            }
        }
    }

    /// The block that nothing may leave, but for an error.
    fn finally(&mut self, size: usize, throws: bool) {
        let outside = std::mem::replace(&mut self.last_part, true);
        self.line("finally {");
        let locals = self.locals.len();
        self.body(size);
        if throws {
            let test = self.expr(Ty::Bool, 1);
            self.line(&format!("if ({test}) {{ throw new TrialError(\"t\"); }}"));
        }
        self.locals.truncate(locals);
        self.line("}");
        self.last_part = outside;
    }

    /// Out of the round, the loop or the function, now and then.
    fn leave(&mut self) {
        if self.last_part {
            return;
        }
        let out = match (self.loops > 0, self.ret, self.rng.below(3)) {
            (true, _, 0) => "break".into(),
            (true, _, 1) => "continue".into(),
            (_, Some(ty), _) => format!("return {}", self.expr(ty, 1)),
            (_, None, _) => "return".into(),
        };
        let test = self.expr(Ty::Bool, 1);
        self.line(&format!("if ({test}) {{\n{out};\n}}"));
    }

    fn local(&mut self, name: &str, ty: Ty) {
        let (name, changes) = (name.to_string(), false);
        self.locals.push(Local { name, ty, changes });
    }

    fn looped(&mut self, size: usize) {
        self.loops += 1;
        let outside = self.locals.len();
        self.body(size);
        self.locals.truncate(outside);
        self.loops -= 1;
    }

    fn assign(&mut self) {
        let can = |l: &&Local| l.changes && (self.loops == 0 || l.ty != Ty::Text);
        let all: Vec<_> = (self.locals.iter().filter(can))
            .map(|l| (l.name.clone(), l.ty))
            .collect();
        if all.is_empty() {
            return self.declare(true);
        }
        let (name, ty) = all[self.rng.below(all.len())].clone();
        let value = match (ty, self.rng.below(4)) {
            (Ty::Int, 0) => format!("{name} + {}", 1 + self.rng.below(3)),
            (Ty::Ints, 0) => format!("List.append({name}, {})", self.expr(Ty::Int, 1)),
            (Ty::Texts, 0) => format!("List.append({name}, {})", self.expr(Ty::Text, 1)),
            (Ty::Map, 0) => format!("Map.set({name}, \"c\", {})", self.expr(Ty::Int, 1)),
            (Ty::Ints, 1) => {
                let to = self.expr(Ty::Int, 1);
                return self.line(&format!("{name}[0] = {to};"));
            }
            (Ty::Ints, 2) => format!(
                "List.sortWith({name}, function(int p, int q) => {})",
                self.rng.of(&[
                    "p <=> q",
                    "q <=> p",
                    "p % 3 <=> q % 3",
                    "(p % 2, p) <=> (q % 2, q)"
                ])
            ),
            _ => self.expr(ty, 2),
        };
        self.line(&format!("{name} = {value};"));
    }

    fn function(&mut self) {
        let name = self.name("f");
        self.locals.clear();
        for _ in 0..2 + self.rng.below(4) {
            let (name, ty) = (self.name("p"), self.rng.of(Ty::ALL));
            self.local(&name, ty);
        }
        let types: Vec<Ty> = self.locals.iter().map(|l| l.ty).collect();
        let params: Vec<_> = (self.locals.iter())
            .map(|l| format!("{} {}", l.ty.name(), l.name))
            .collect();
        let ret = self.rng.of(Ty::ALL);
        self.ret = Some(ret);
        if self.rng.pct(15) {
            self.line("#[UncheckedOverflow]");
        }
        self.line(&format!(
            "function {name}({}): {} {{",
            params.join(", "),
            ret.name()
        ));
        // Half of them only look: such a function is answered in place.
        if self.rng.pct(50) {
            self.body(6);
        }
        let result = self.expr(ret, 3);
        self.line(&format!("return {result};\n}}\n"));
        self.fns.push((name, types, ret));
    }
}

pub(super) fn program(seed: u64) -> String {
    let mut g = Gen {
        rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
        locals: Vec::new(),
        fns: Vec::new(),
        last: 0,
        src: HEAD.into(),
        names: 0,
        loops: 0,
        ret: None,
        last_part: false,
    };
    for _ in 0..2 + g.rng.below(4) {
        g.function();
    }
    g.locals.clear();
    g.ret = None;
    g.line("#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {");
    for _ in 0..4 + g.rng.below(5) {
        g.declare(true);
    }
    g.body(8);
    for f in 0..g.fns.len() {
        g.line("for (int round in [0, 1, 2]) {");
        let outside = g.locals.len();
        g.local("round", Ty::Int);
        let call = g.call(f, 2);
        g.line(&format!("discard Debug.dump({call});\n}}"));
        g.locals.truncate(outside);
    }
    g.line("}");
    g.src
}
