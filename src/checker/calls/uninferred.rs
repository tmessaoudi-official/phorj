//! An un-inferred type argument (GENERIC-WILDCARD-ALIAS, 2026-12-10).
//!
//! A generic construction whose arguments do not mention a type parameter used to give that
//! parameter the `Ty::Error` wildcard, and `assignable_with` binds a wildcard argument to any
//! concrete one. So `var b = new Bag(); Bag<int> c = b; Bag<float> d = b;` checked clean, the one
//! instance was then used at two types, and the three legs did three different things. Two rules
//! close it, and a third keeps a merge from re-opening it:
//!
//! * A generic CLASS construction takes an un-inferred parameter from the declared type of the
//!   position it is written in (`Bag<int> b = new Bag();`, a `return`, a concrete parameter, a field
//!   or static initializer, an assignment target) or is refused. An instance is shared, so any path
//!   that lets it reach two typed slots is a hole; refusing where it is made closes every path.
//! * A `var` cannot take a type through which a wildcard argument could later hold another
//!   instantiation: a `mutable var` (`mutable var o = new None(); o = new Some("x");`), or one whose
//!   wildcard sits under a collection or class (`var xs = [new None()]` grows by `append`). An
//!   immutable `var r = new Success(1);` stays allowed: the enum value never changes and holds no
//!   value of the missing argument, so reading it at two instantiations is unobservable.
//!
//! * Every merge of two types (match arms, an `if` expression, list and map literals, a generic
//!   binding, `??`) takes the concrete argument where one side holds the wildcard
//!   ([`fill_wildcards`]), so `[new None(), new Some("x")]` is a `List<Opt<string>>`, never a
//!   `List<Opt<?>>` that a later `Opt<int>` slot would accept.
//!
//! The first two are `E-GENERIC-UNINFERRED` (the code's name RULED by DEC-668, which also admits an
//! explicit `new Bag<int>()`, queued as GENERIC-NEW-EXPLICIT-ARGS). Until that lands, a
//! construction nested in another generic construction's argument (`Cell<Bag<int>> c = new
//! Cell(new Bag());`) is refused: the outer parameter is still being inferred, so it gives the
//! inner one nothing to take; so is one passed to a generic function or native
//! (`bags.append(new Bag())`), whose parameter is its own `T`, not a declared type.

use super::*;

impl Checker {
    /// Check `e` where the declared type `expected` is known. When `e` is a construction, its
    /// un-inferred type parameters are taken from `expected` (see [`Self::class_inst_args`]); any
    /// other expression is checked exactly as [`Self::check_expr`] would. The slot is keyed by the
    /// construction's own span, so a construction nested inside `e` never reads it.
    pub(in crate::checker) fn check_expr_against(
        &mut self,
        e: &crate::ast::Expr,
        expected: &Ty,
    ) -> Ty {
        let crate::ast::Expr::New(_, span) = e else {
            return self.check_expr(e);
        };
        let key = span.start;
        let prev = self.ctor_expected.replace((key, expected.clone()));
        let t = self.check_expr(e);
        self.ctor_expected = prev;
        t
    }

    /// The declared type of an assignment target that names it directly: a local, or `this.f`.
    pub(in crate::checker) fn assign_target_ty(&self, target: &crate::ast::Expr) -> Option<Ty> {
        use crate::ast::Expr;
        match target {
            Expr::Ident(name, _) => self.lookup(name),
            Expr::Member {
                object,
                name,
                safe: false,
                ..
            } if matches!(**object, Expr::This(_)) => {
                let class = self.cur_class.as_ref()?;
                self.classes.get(class)?.fields.get(name).cloned()
            }
            _ => None,
        }
    }

    /// The type arguments of a generic class construction: each one the constructor arguments
    /// inferred (`theta`), with any wildcard in it filled from the expected type, else the one the
    /// expected type names, else refused. `new Cell(new None())` infers `Cell<Opt<?>>`: the `?` is
    /// as un-inferred as a parameter nothing mentions. When checking the arguments reported an
    /// error (`failed`), the refusal stays silent: that error already refuses the program.
    pub(in crate::checker) fn class_inst_args(
        &mut self,
        name: &str,
        type_params: &[String],
        theta: &HashMap<String, Ty>,
        failed: bool,
        span: Span,
    ) -> Vec<Ty> {
        let expected = match &self.ctor_expected {
            Some((key, t)) if *key == span.start => expected_args(t, name, type_params.len()),
            _ => None,
        };
        let mut missing = Vec::new();
        let args = type_params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let t = match (theta.get(p), &expected) {
                    (Some(t), Some(from)) => fill_wildcards(t.clone(), &from[i]),
                    (Some(t), None) => t.clone(),
                    (None, Some(from)) => from[i].clone(),
                    (None, None) => Ty::Error,
                };
                if matches!(t, Ty::Error) || holds_wildcard_arg(&t) {
                    missing.push(p.as_str());
                }
                t
            })
            .collect();
        if !missing.is_empty() && !failed {
            self.err_coded(
                span,
                format!(
                    "cannot infer `{}` of `{name}`: the constructor's arguments do not name it",
                    missing.join("`, `")
                ),
                "E-GENERIC-UNINFERRED",
                Some(format!(
                    "write the type where the value goes, e.g. `{name}<{}> x = new {name}(…);`",
                    type_params.join(", ")
                )),
            );
        }
        args
    }

    /// `var name = init;` where `init` has the type `actual`: refuse a wildcard argument the binding
    /// could later fill with another instantiation (the module doc). After an earlier error the
    /// wildcard may be that error's poison, so the rule stays silent then (the program is refused
    /// either way).
    pub(in crate::checker) fn refuse_uninferred_var(
        &mut self,
        span: Span,
        name: &str,
        actual: &Ty,
        mutable: bool,
    ) -> bool {
        let open = if mutable {
            holds_wildcard_arg(actual)
        } else {
            self.wildcard_writable(actual)
        };
        if !self.errors.is_empty() || !open {
            return false;
        }
        let shown = actual.to_string().replace("<error>", "?");
        self.err_coded(
            span,
            format!("cannot infer the type of `{name}`: nothing names the `?` in `{shown}`"),
            "E-GENERIC-UNINFERRED",
            Some(format!(
                "write the type, e.g. `{shown} {name} = …;` with each `?` filled in"
            )),
        );
        true
    }
}

impl Checker {
    /// Whether a wildcard argument in the immutable value type `t` sits where it can be written:
    /// under a collection or a class. Under an enum or a tuple head it cannot (both are values).
    fn wildcard_writable(&self, t: &Ty) -> bool {
        let at = |x: &Ty| !matches!(x, Ty::Error) && self.wildcard_writable(x);
        match t {
            Ty::Named(n, args) if self.enums.contains_key(n) => args.iter().any(at),
            Ty::Tuple(args, _) => args.iter().any(at),
            Ty::Optional(inner) => at(inner),
            _ => holds_wildcard_arg(t),
        }
    }
}

/// The expected type's arguments for a construction of `name` with `n` parameters: the type
/// itself, or the inner type of an optional (`Bag<int>? b = new Bag();`).
fn expected_args(t: &Ty, name: &str, n: usize) -> Option<Vec<Ty>> {
    match t {
        Ty::Optional(inner) => expected_args(inner, name, n),
        Ty::Named(m, args) if m == name && args.len() == n => Some(args.clone()),
        _ => None,
    }
}

/// `a` with each wildcard argument replaced by the argument `b` has in the same place, where the
/// two share a shape (`Opt<?>` and `Opt<string>` give `Opt<string>`). Used wherever two types that
/// accept each other merge, so a wildcard never absorbs the concrete side: `assignable_with` binds a
/// wildcard to anything, so keeping it would let a later `Opt<int>` take the `Opt<string>`.
pub(in crate::checker) fn fill_wildcards(a: Ty, b: &Ty) -> Ty {
    let fill = |x: Ty, y: &Ty| match x {
        Ty::Error => y.clone(),
        x => fill_wildcards(x, y),
    };
    let fill_all =
        |xs: Vec<Ty>, ys: &[Ty]| xs.into_iter().zip(ys).map(|(x, y)| fill(x, y)).collect();
    match (a, b) {
        (Ty::Named(n, xs), Ty::Named(m, ys)) if n == *m && xs.len() == ys.len() => {
            Ty::Named(n, fill_all(xs, ys))
        }
        (Ty::Tuple(xs, l), Ty::Tuple(ys, _)) if xs.len() == ys.len() => {
            Ty::Tuple(fill_all(xs, ys), l)
        }
        (Ty::List(x), Ty::List(y)) => Ty::List(Box::new(fill(*x, y))),
        (Ty::Set(x), Ty::Set(y)) => Ty::Set(Box::new(fill(*x, y))),
        (Ty::FixedList(x, n), Ty::FixedList(y, _)) => Ty::FixedList(Box::new(fill(*x, y)), n),
        (Ty::Map(k, v), Ty::Map(k2, v2)) => Ty::Map(Box::new(fill(*k, k2)), Box::new(fill(*v, v2))),
        (Ty::Optional(x), Ty::Optional(y)) => Ty::Optional(Box::new(fill(*x, y))),
        (Ty::Optional(x), y) => Ty::Optional(Box::new(fill(*x, y))),
        (a, _) => a,
    }
}

/// Whether `t` holds `Ty::Error` as a type ARGUMENT somewhere (a top-level `Ty::Error` is an
/// earlier error's poison and is reported where it arose).
pub(in crate::checker) fn holds_wildcard_arg(t: &Ty) -> bool {
    let inner = |x: &Ty| matches!(x, Ty::Error) || holds_wildcard_arg(x);
    match t {
        Ty::Named(_, args) | Ty::Tuple(args, _) => args.iter().any(inner),
        Ty::List(e) | Ty::Set(e) | Ty::FixedList(e, _) | Ty::Optional(e) => inner(e),
        Ty::Map(k, v) => inner(k) || inner(v),
        _ => false,
    }
}
