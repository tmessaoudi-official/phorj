//! What a random program asks of enums, documents and callbacks.

use super::expr::Ty;
use super::program::Gen;

impl Gen {
    /// A `List<int>` that a native makes with a function of the program.
    pub(super) fn by_callback(&mut self, d: usize) -> String {
        let (xs, p) = (self.expr(Ty::Ints, d), self.name("p"));
        let beside = self.number();
        match self.rng.below(2) {
            0 => format!("List.map({xs}, function(int {p}) => {p} * 2 + {beside})"),
            _ => format!("List.filter({xs}, function(int {p}) => {p} > {beside})"),
        }
    }

    pub(super) fn reduced(&mut self, d: usize) -> String {
        let (xs, p, q) = (self.expr(Ty::Ints, d), self.name("p"), self.name("q"));
        let op = self.rng.of(&["+", "-", "*"]);
        format!(
            "List.reduce({xs}, {}, function(int {p}, int {q}) => {p} {op} {q})",
            self.number()
        )
    }

    pub(super) fn of_shape(&mut self, d: usize) -> String {
        let shape = self.expr(Ty::Shape, d);
        let [dot, circle, both, name] = [0; 4].map(|_| self.name("m"));
        let arms = match self.rng.below(3) {
            0 => format!("Shape.Circle({circle}) => {circle}, default => {}", self.number()),
            _ => format!(
                "Shape.Dot() => {}, Shape.Circle({circle}) => {circle} + {}, \
                 Shape.Box({both}, {dot}) => {both} - {dot}, Shape.Named({name}) => String.length({name})",
                self.number(),
                self.number()
            ),
        };
        format!("(match ({shape}) {{ {arms} }})")
    }

    pub(super) fn of_json(&mut self, d: usize) -> String {
        let json = self.expr(Ty::Json, d);
        let [n, s, b, m] = [0; 4].map(|_| self.name("m"));
        let arms = [
            format!("Json.Int({n}) => {n} + {}", self.number()),
            format!("Json.String({s}) => String.length({s})"),
            format!(
                "Json.Bool({b}) => if ({b}) {{ 1 }} else {{ {} }}",
                self.number()
            ),
            format!("Json.Object({m}) => Map.size({m})"),
            format!("Json.Array({s}) => List.length({s})"),
            format!("Json.Float({m}) => {}", self.number()),
            format!("Json.Null() => {}", self.number()),
        ];
        let from = self.rng.below(arms.len());
        let some: Vec<_> = arms[from..].to_vec();
        format!(
            "(match ({json}) {{ {}, default => {} }})",
            some.join(", "),
            self.number()
        )
    }
}
