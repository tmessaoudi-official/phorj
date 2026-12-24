//! Where the PHP leg has to make an `empty` value: what the checker records of each place, and its key.

/// An expression by where it starts and which form it is: `f` and `f.g` start at one place.
pub type ExprKey = (usize, std::mem::Discriminant<crate::ast::Expr>);

/// The key of `e`, which a pass before the backends may give another form in the same place: a tuple
/// becomes a list, a construction or a pipe a call.
pub fn expr_key(e: &crate::ast::Expr) -> ExprKey {
    use crate::ast::Expr;
    let none = crate::token::Span {
        start: 0,
        len: 0,
        line: 0,
        col: 0,
    };
    let start = super::Checker::expr_span(e).start;
    let form = match e {
        Expr::New(inner, _) => return expr_key(inner),
        Expr::Tuple(..) => std::mem::discriminant(&Expr::List(Vec::new(), none)),
        Expr::Pipe { .. } => std::mem::discriminant(&Expr::Call {
            callee: Box::new(Expr::Null(none)),
            args: Vec::new(),
            type_args: Vec::new(),
            span: none,
        }),
        e => std::mem::discriminant(e),
    };
    (start, form)
}

/// Where in an argument the function value stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoidCallback {
    /// It is the argument.
    Itself,
    /// In each element of a list, or each value of a map.
    Each(Box<VoidCallback>),
    /// In some places of a tuple.
    Parts(Vec<Option<VoidCallback>>),
    /// In what the argument, a function itself, returns.
    Result(Box<VoidCallback>),
    /// In an instance (`Box<() => T>`), where PHP cannot be handed another one.
    Inside,
}

impl VoidCallback {
    /// How the PHP helper is told where to look; `None` when it cannot reach the place.
    pub fn php(&self) -> Option<String> {
        Some(match self {
            VoidCallback::Itself => "true".into(),
            VoidCallback::Each(s) => format!("['each' => {}]", s.php()?),
            VoidCallback::Result(s) => format!("['result' => {}]", s.php()?),
            VoidCallback::Parts(parts) => {
                let mut php = Vec::new();
                for (i, s) in parts.iter().enumerate() {
                    if let Some(s) = s {
                        php.push(format!("{i} => {}", s.php()?));
                    }
                }
                format!("[{}]", php.join(", "))
            }
            VoidCallback::Inside => return None,
        })
    }
}

/// What a call gives, as far as `empty` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldEmpty {
    /// Always `empty`: the call is typed `void` or `empty`.
    Always,
    /// Anything else, or visits that disagree.
    Unknown,
}
