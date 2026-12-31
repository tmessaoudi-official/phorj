//! The expressions of a program made at random.

use super::program::Gen;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ty {
    Int,
    Float,
    Bool,
    Text,
    Ints,
    Texts,
    Map,
    Shape,
    Node,
    Opt,
    Json,
}

impl Ty {
    /// The common ones twice.
    pub(super) const ALL: &'static [Ty] = &[
        Ty::Int,
        Ty::Int,
        Ty::Text,
        Ty::Text,
        Ty::Bool,
        Ty::Float,
        Ty::Ints,
        Ty::Texts,
        Ty::Map,
        Ty::Shape,
        Ty::Node,
        Ty::Opt,
        Ty::Json,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Bool => "bool",
            Ty::Text => "string",
            Ty::Ints => "List<int>",
            Ty::Texts => "List<string>",
            Ty::Map => "Map<string, int>",
            Ty::Shape => "Shape",
            Ty::Node => "Node",
            Ty::Opt => "int?",
            Ty::Json => "Json",
        }
    }
}

/// How deep an expression inside a text may be. It holds no brace and no quote.
const IN_TEXT: usize = 1;

impl Gen {
    fn local_of(&mut self, ty: Ty) -> Option<String> {
        let next = self.last + 1;
        let beside = self.locals.get(next).is_some_and(|l| l.ty == ty) && self.rng.pct(60);
        let fit = |i: &usize| self.locals[*i].ty == ty;
        let all: Vec<usize> = (0..self.locals.len()).filter(fit).collect();
        if all.is_empty() {
            return None;
        }
        self.last = if beside { next } else { self.rng.of(&all) };
        Some(self.locals[self.last].name.clone())
    }

    /// A call of the `f`th function.
    pub(super) fn call(&mut self, f: usize, depth: usize) -> String {
        let (name, types, _) = self.fns[f].clone();
        let args: Vec<String> = types.iter().map(|t| self.expr(*t, depth.min(1))).collect();
        format!("{name}({})", args.join(", "))
    }

    fn some_call(&mut self, ty: Ty, depth: usize) -> Option<String> {
        let all: Vec<usize> = (0..self.fns.len())
            .filter(|f| self.fns[*f].2 == ty)
            .collect();
        (!all.is_empty()).then(|| {
            let f = self.rng.of(&all);
            self.call(f, depth)
        })
    }

    pub(super) fn expr(&mut self, ty: Ty, depth: usize) -> String {
        if depth == 0 || self.rng.pct(35) {
            if let Some(local) = self.local_of(ty) {
                return local;
            }
        }
        if depth == 0 {
            return self.literal(ty);
        }
        if self.rng.pct(15) {
            if let Some(call) = self.some_call(ty, depth - 1) {
                return call;
            }
        }
        let d = depth - 1;
        match ty {
            Ty::Int => match self.rng.below(9) {
                7 => self.reduced(d),
                8 => format!("wrap({}, {})", self.expr(ty, d), self.expr(ty, d)),
                0 => {
                    let (test, a, b) = (self.expr(Ty::Bool, d), self.expr(ty, d), self.expr(ty, d));
                    format!("(if ({test}) {{ {a} }} else {{ {b} }})")
                }
                1 => self.of_shape(d),
                2 => self.of_json(d),
                3 => format!(
                    "(Map.get({}, {}) ?? {})",
                    self.expr(Ty::Map, d),
                    self.expr(Ty::Text, d),
                    self.expr(ty, d)
                ),
                4 => format!("{}[\"a\"]", self.place(Ty::Map)),
                _ => self.plain_int(d),
            },
            Ty::Float => {
                let (a, op) = (self.expr(ty, d), self.rng.of(&["+", "-", "*", "/"]));
                match op {
                    "/" if self.rng.pct(97) => format!("({a} / 4.0)"),
                    _ => format!("({a} {op} {})", self.expr(ty, d)),
                }
            }
            Ty::Bool => self.bool(d),
            Ty::Text => self.text(d),
            Ty::Ints if self.rng.pct(25) => self.by_callback(d),
            Ty::Ints | Ty::Texts => {
                let of = if ty == Ty::Ints { Ty::Int } else { Ty::Text };
                let n = 1 + self.rng.below(4);
                let parts: Vec<_> = (0..n).map(|_| self.expr(of, d)).collect();
                format!("[{}]", parts.join(", "))
            }
            Ty::Map => {
                let keys = &[
                    "b",
                    "cc",
                    "d",
                    "a key that is too long to be kept in a value",
                ];
                let mut out = format!("[\"a\" => {}", self.expr(Ty::Int, d));
                for key in &keys[..self.rng.below(4)] {
                    out += &format!(", \"{key}\" => {}", self.expr(Ty::Int, d));
                }
                out + "]"
            }
            Ty::Shape => match self.rng.below(4) {
                0 => "new Shape.Dot()".into(),
                1 => format!("new Shape.Circle({})", self.expr(Ty::Int, d)),
                2 => {
                    let (w, h) = (self.expr(Ty::Int, d), self.expr(Ty::Int, d));
                    format!("new Shape.Box({w}, {h})")
                }
                _ => format!("new Shape.Named({})", self.expr(Ty::Text, d)),
            },
            Ty::Node => {
                let (n, s) = (self.expr(Ty::Int, d), self.expr(Ty::Text, d));
                format!("new Node({n}, {s}, {})", self.expr(Ty::Bool, d))
            }
            Ty::Opt if self.rng.pct(50) => {
                let (m, key) = (self.expr(Ty::Map, d), self.expr(Ty::Text, d));
                format!("Map.get({m}, {key})")
            }
            Ty::Opt => format!("maybe({})", self.expr(Ty::Int, d)),
            Ty::Json => format!("json({})", self.expr(Ty::Int, d)),
        }
    }

    fn literal(&mut self, ty: Ty) -> String {
        match ty {
            Ty::Int => self
                .rng
                .of(&["0", "1", "2", "3", "7", "-1", "-4", "300", "5000000000"]),
            Ty::Float => self.rng.of(&["0.0", "0.5", "-1.5", "3.0", "1.0e300"]),
            Ty::Bool => return format!("{} == 1", self.number()),
            Ty::Text => self.rng.of(&[
                "\"\"",
                "\"a\"",
                "\"cc\"",
                "\"\u{e9}t\u{e9}\"",
                "\"a text that is too long to be kept in a value\"",
            ]),
            Ty::Ints => "[3, 1, 2]",
            Ty::Texts => "[\"b\", \"a\"]",
            Ty::Map => "[\"a\" => 1, \"cc\" => 2]",
            Ty::Shape => "new Shape.Dot()",
            Ty::Node => "new Node(1, \"n\", false)",
            Ty::Opt => "maybe(1)",
            Ty::Json => "json(4)",
        }
        .into()
    }

    /// A local, or a literal in a local's place where an index or a field can follow.
    fn place(&mut self, ty: Ty) -> String {
        match self.local_of(ty) {
            Some(local) => local,
            None => format!("({})", self.literal(ty)),
        }
    }

    pub(super) fn number(&mut self) -> String {
        let local = self.local_of(Ty::Int);
        local.unwrap_or_else(|| format!("{}", self.rng.below(9)))
    }

    /// An `int` without a brace or a quote.
    fn plain_int(&mut self, depth: usize) -> String {
        if depth == 0 {
            return self.number();
        }
        let d = depth - 1;
        let of = |g: &mut Gen, ty: Ty| g.local_of(ty);
        let measured = match self.rng.below(12) {
            0 | 1 => of(self, Ty::Text).map(|s| format!("String.length({s})")),
            2 => of(self, Ty::Ints).map(|s| format!("List.length({s})")),
            3 => of(self, Ty::Texts).map(|s| format!("List.length({s})")),
            4 => of(self, Ty::Map).map(|s| format!("Map.size({s})")),
            5 => of(self, Ty::Node).map(|s| format!("{s}.n")),
            6 => of(self, Ty::Node).map(|s| format!("{s}.sum({})", self.plain_int(d))),
            7 => of(self, Ty::Ints).map(|s| format!("{s}[{}]", self.rng.of(&["0", "0", "0", "1"]))),
            8 => of(self, Ty::Opt).map(|s| format!("({s} ?? {})", self.plain_int(d))),
            _ => None,
        };
        measured.unwrap_or_else(|| {
            let (a, op) = (self.plain_int(d), self.rng.of(&["+", "-", "*", "%", "/"]));
            match op {
                "%" | "/" if self.rng.pct(97) => format!("({a} {op} {})", 1 + self.rng.below(9)),
                _ => format!("({a} {op} {})", self.plain_int(d)),
            }
        })
    }

    fn bool(&mut self, d: usize) -> String {
        match self.rng.below(13) {
            11 => {
                let (a, b) = (self.expr(Ty::Float, d), self.expr(Ty::Float, d));
                format!(
                    "({a} {} {b})",
                    self.rng.of(&["<", ">", "<=", ">=", "==", "!="])
                )
            }
            12 => {
                let (a, b) = (self.expr(Ty::Float, d), self.expr(Ty::Float, d));
                let (m, n) = (self.plain_int(d), self.plain_int(d));
                format!(
                    "(({a}, {m}) {} ({b}, {n}))",
                    self.rng.of(&["<", ">", "<=", ">="])
                )
            }
            0..=2 => {
                let (a, b) = (self.plain_int(d), self.plain_int(d));
                format!(
                    "({a} {} {b})",
                    self.rng.of(&["<", ">", "<=", ">=", "==", "!="])
                )
            }
            3 => {
                let (a, b) = (self.expr(Ty::Text, d), self.expr(Ty::Text, d));
                format!("({a} {} {b})", self.rng.of(&["==", "!="]))
            }
            4 => format!("!{}", self.place(Ty::Bool)),
            5 | 6 => {
                let (a, b) = (self.expr(Ty::Bool, d), self.expr(Ty::Bool, d));
                format!("({a} {} {b})", self.rng.of(&["&&", "||"]))
            }
            7 => {
                // Not `is null`, behind which the checker takes the local for an `int`.
                let (opt, some) = (self.expr(Ty::Opt, d), self.name("m"));
                let yes = self.expr(Ty::Bool, 0);
                format!("(match ({opt}) {{ null => {yes}, {some} => {some} > 1 }})")
            }
            8 => {
                let [a, b, c, e] = [0; 4].map(|_| self.plain_int(d));
                format!(
                    "(({a}, {b}) {} ({c}, {e}))",
                    self.rng.of(&["<", ">", "<=", ">="])
                )
            }
            9 => format!(
                "List.contains({}, {})",
                self.expr(Ty::Ints, d),
                self.expr(Ty::Int, d)
            ),
            _ => format!(
                "Map.has({}, {})",
                self.expr(Ty::Map, d),
                self.expr(Ty::Text, d)
            ),
        }
    }

    fn text(&mut self, d: usize) -> String {
        match self.rng.below(8) {
            0 => format!("{}.s", self.place(Ty::Node)),
            1 => format!("{}.text()", self.place(Ty::Node)),
            2 => format!("{}[0]", self.place(Ty::Texts)),
            3 => {
                let (test, a, b) = (
                    self.expr(Ty::Bool, d),
                    self.expr(Ty::Text, d),
                    self.expr(Ty::Text, d),
                );
                format!("(if ({test}) {{ {a} }} else {{ {b} }})")
            }
            _ => {
                let mut out = String::from("\"");
                for _ in 0..2 + self.rng.below(3) {
                    let part = match self.local_of(Ty::Text) {
                        Some(text) if self.rng.pct(55) => text,
                        _ => self.plain_int(IN_TEXT),
                    };
                    out += &format!("{{{part}}}{}", self.rng.of(&["", "", "", " "]));
                }
                out + "\""
            }
        }
    }
}
