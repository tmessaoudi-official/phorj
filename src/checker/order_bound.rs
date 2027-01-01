//! Which types are ordered, and the compiler-known bound that says so of a type parameter (DEC-826).
//!
//! `int`, `float`, `string`, `bool`, `decimal`, `bytes` and tuples of them have one order on every leg:
//! the native comparators (`native::list_order`, `value::compare_ord`) and the PHP helper
//! `__phorj_order`. Nothing else has, so an ordering native, and `<` or `<=>` on a type parameter, is
//! refused here at check time; before, a list of anything else "sorted" to itself.
//!
//! The bound is the injected interface `Core.Bound.Ordered`. It has no members and no implementer: a
//! type satisfies it by being ordered. A native asks for it by the path `native::bounds::ORDERED`, which
//! no declaration can spell, so a program's own `interface Ordered` is an ordinary interface.
//!
//! PHP carries a `decimal` as a string, so there a value does not say how it compares. The checker
//! knows, and records it per site ([`OrderFacts`]) for `order_witness` to thread into the PHP program.

use super::dropped_params::bound_hint;
use super::*;
use crate::native::bounds::ORDERED;
use std::collections::HashSet;

/// How the values at one site compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderShape {
    /// No type was inferred (an argument that is an error or never returns), so no value arrives.
    Unknown,
    /// By the value itself: `int`, `float`, `bool`, `string` and `bytes`.
    Plain,
    Decimal,
    /// As the caller of the declaration that binds this type parameter says.
    Param(String),
    /// Position by position; at least one is not [`OrderShape::Plain`].
    Tuple(Vec<OrderShape>),
    /// One site checked twice with two answers: the PHP leg refuses it rather than pick one.
    Conflict,
}

impl OrderShape {
    /// The type parameters it depends on.
    pub(super) fn params(&self) -> Vec<&String> {
        match self {
            OrderShape::Param(p) => vec![p],
            OrderShape::Tuple(parts) => parts.iter().flat_map(OrderShape::params).collect(),
            OrderShape::Unknown
            | OrderShape::Plain
            | OrderShape::Decimal
            | OrderShape::Conflict => Vec::new(),
        }
    }
}

/// What the checker learned about ordering, for the PHP leg. Sites are keyed by `Span.start`.
#[derive(Debug, Default, Clone)]
pub struct OrderFacts {
    /// The injected bounds in scope (`Ordered` and `Key`, once one is imported from `Core.Bound`).
    pub bounds: HashSet<String>,
    /// A call of an ordering native: how its element or key compares.
    pub natives: HashMap<usize, OrderShape>,
    /// A call or construction whose callee declares `Ordered` parameters: one shape for each, in order.
    pub calls: HashMap<usize, Vec<OrderShape>>,
    /// `<`, `>`, `<=`, `>=` or `<=>` that PHP's own operator would answer differently.
    pub operators: HashMap<usize, OrderShape>,
    /// A function or method declaration: its `Ordered` parameters, and a static's class's after them.
    pub functions: HashMap<usize, Vec<String>>,
    /// A class's own `Ordered` parameters.
    pub classes: HashMap<String, Vec<String>>,
}

/// Two visits of one site: an unknown one gives way, two different answers are a conflict.
pub(super) fn merge(old: OrderShape, new: OrderShape) -> OrderShape {
    match (old, new) {
        (OrderShape::Unknown, x) | (x, OrderShape::Unknown) => x,
        (OrderShape::Tuple(a), OrderShape::Tuple(b)) if a.len() == b.len() => {
            OrderShape::Tuple(a.into_iter().zip(b).map(|(a, b)| merge(a, b)).collect())
        }
        // A tuple of plain parts is written `Plain`.
        (OrderShape::Tuple(a), OrderShape::Plain) | (OrderShape::Plain, OrderShape::Tuple(a)) => {
            let plain = |a| merge(a, OrderShape::Plain);
            OrderShape::Tuple(a.into_iter().map(plain).collect())
        }
        (a, b) if a == b => a,
        _ => OrderShape::Conflict,
    }
}

impl Checker {
    /// Note each injected bound, and which declarations take `Ordered` parameters.
    pub(super) fn collect_order_facts(&mut self, program: &Program) {
        use crate::ast::{ClassMember, FunctionDecl, Item, Modifier};
        let facts = &mut self.reified_operands.order;
        facts.bounds = program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Interface(i)
                    if i.injected && enforce_injected::module_of(&i.name) == Some("Bound") =>
                {
                    Some(i.name.clone())
                }
                _ => None,
            })
            .collect();
        if !facts.bounds.contains("Ordered") {
            return;
        }
        let ordered = |bounds: &[(String, String)]| -> Vec<String> {
            let named = |(p, b): &(String, String)| (b == "Ordered").then(|| p.clone());
            bounds.iter().filter_map(named).collect()
        };
        let mut method = |f: &FunctionDecl, class: &[String]| {
            let mut names = ordered(&f.type_param_bounds);
            if f.modifiers.contains(&Modifier::Static) {
                let own = |p: &&String| !f.type_params.contains(p);
                names.extend(class.iter().filter(own).cloned());
            }
            if !names.is_empty() {
                facts.functions.insert(f.span.start, names);
            }
        };
        let mut classes = HashMap::new();
        for item in &program.items {
            let (members, class) = match item {
                Item::Function(f) => {
                    method(f, &[]);
                    continue;
                }
                Item::Class(c) => (&c.members, ordered(&c.type_param_bounds)),
                Item::Trait(t) => (&t.members, Vec::new()),
                Item::Interface(_) | Item::Enum(_) | Item::Test { .. } => continue,
                crate::item_leaves!() => continue,
            };
            for m in members {
                if let ClassMember::Method(f) = m {
                    method(f, &class);
                }
            }
            if let (Item::Class(c), false) = (item, class.is_empty()) {
                classes.insert(c.name.clone(), class);
            }
        }
        facts.classes = classes;
    }

    /// What `n` asks of its type parameters, as a declaration's bounds are written.
    pub(super) fn native_bounds(n: &crate::native::NativeFn) -> Vec<(String, String)> {
        crate::native::bounds::type_bounds(n.module, n.name)
            .iter()
            .map(|(p, b)| (p.to_string(), b.to_string()))
            .collect()
    }

    /// Whether `name` is an injected bound here: not a type, and no interface of the program's own.
    pub(super) fn is_known_bound(&self, name: &str) -> bool {
        self.reified_operands.order.bounds.contains(name)
            && !self.active_type_params.iter().any(|p| p == name)
    }

    pub(super) fn means_ordered(&self, bound: &str) -> bool {
        bound == ORDERED || (bound == "Ordered" && self.is_known_bound(bound))
    }

    /// The first part of `ty` that has no order, `None` when all of it has.
    pub(super) fn unordered_part(&self, ty: &Ty) -> Option<Ty> {
        match ty {
            Ty::Int | Ty::Float | Ty::String | Ty::Bool | Ty::Decimal | Ty::Bytes => None,
            Ty::Error | Ty::Never => None,
            Ty::Tuple(parts, _) => parts.iter().find_map(|p| self.unordered_part(p)),
            Ty::Param(p) if self.param_is_ordered(p) => None,
            Ty::Param(_)
            | Ty::Unknown
            | Ty::Html
            | Ty::Attr
            | Ty::Void
            | Ty::Empty
            | Ty::Named(..)
            | Ty::List(_)
            | Ty::FixedList(..)
            | Ty::Map(..)
            | Ty::Set(_)
            | Ty::Optional(_)
            | Ty::Null
            | Ty::Union(_)
            | Ty::Intersection(_)
            | Ty::Function(..) => Some(ty.clone()),
        }
    }

    pub(super) fn param_is_ordered(&self, param: &str) -> bool {
        // Every key type is an ordered one.
        self.param_is_key(param) || self.param_has(param, |b| self.means_ordered(b))
    }

    pub(super) fn param_has(&self, param: &str, bound: impl Fn(&str) -> bool) -> bool {
        self.active_type_param_bounds
            .iter()
            .any(|(p, b)| p == param && bound(b))
    }

    fn unordered_hint(&self, bad: &Ty, native: bool) -> String {
        match bad {
            Ty::Param(p) => bound_hint(p, "Ordered"),
            Ty::Unknown => "the test for a generic class says nothing of its type arguments: keep the \
                 value under its full type, as in `Box<int>`"
                .into(),
            Ty::Optional(_) => {
                "`null` has no place in an order: drop the nulls first, or say where they go with a \
                 `List.sortWith` comparison"
                    .into()
            }
            _ if native => "ordered are `int`, `float`, `string`, `bool`, `decimal`, `bytes` and tuples \
                 of them: take such a key with `List.sortBy`, `List.minBy` or `List.maxBy`, or \
                 compare two elements yourself with `List.sortWith`"
                .into(),
            _ => "ordered are `int`, `float`, `string`, `bool`, `decimal`, `bytes` and tuples of them"
                .into(),
        }
    }

    /// `E-NOT-ORDERED`: `bad`, the unordered part of `ty`, where an order is needed.
    pub(super) fn not_ordered(&mut self, ty: &Ty, bad: &Ty, native: bool, span: Span) -> Ty {
        let part = if bad == ty {
            String::new()
        } else {
            format!(" (its `{bad}`)")
        };
        let hint = self.unordered_hint(bad, native);
        let msg = format!("`{ty}`{part} has no order");
        self.err_coded(span, msg, "E-NOT-ORDERED", Some(hint))
    }

    /// Check `ty`, bound to type parameter `param`, against `bound` when that is one the compiler
    /// knows. `false` when it is not: an ordinary interface or trait, the caller's to check.
    pub(super) fn enforce_known_bound(
        &mut self,
        param: &str,
        bound: &str,
        ty: &Ty,
        span: Span,
    ) -> bool {
        if key_carry::is_carried(bound) {
            return true;
        }
        if !self.means_ordered(bound) {
            return self.enforce_key_bound(param, bound, ty, span);
        }
        if let Some(bad) = self.unordered_part(ty) {
            if bound == ORDERED {
                self.not_ordered(ty, &bad, true, span);
            } else {
                let hint = self.unordered_hint(&bad, false);
                self.err_coded(
                    span,
                    format!(
                        "type argument `{ty}` for `{param}` does not satisfy the bound `: {bound}`"
                    ),
                    "E-BOUND-NOT-SATISFIED",
                    Some(hint),
                );
            }
        }
        true
    }

    pub(super) fn order_shape(&self, ty: &Ty) -> OrderShape {
        match ty {
            Ty::Decimal => OrderShape::Decimal,
            Ty::Param(p) if self.param_is_key(p) => OrderShape::Plain, // no key is a decimal
            Ty::Param(p) => OrderShape::Param(p.clone()),
            Ty::Tuple(parts, _) => {
                let parts: Vec<_> = parts.iter().map(|p| self.order_shape(p)).collect();
                if parts.iter().all(|p| *p == OrderShape::Plain) {
                    OrderShape::Plain
                } else {
                    OrderShape::Tuple(parts)
                }
            }
            Ty::Error | Ty::Never | Ty::Unknown => OrderShape::Unknown,
            _ => OrderShape::Plain, // `unordered_part` has refused the rest
        }
    }

    /// Record how each `Ordered` parameter of the callee compares at this call.
    pub(super) fn record_order_call(
        &mut self,
        bounds: &[(String, String)],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        self.record_key_call(bounds, theta, span);
        self.record_heir_call(bounds, theta, span);
        let shape = |p: &String| {
            theta
                .get(p)
                .map_or(OrderShape::Unknown, |t| self.order_shape(t))
        };
        if let Some((p, _)) = bounds.iter().find(|(_, b)| b == ORDERED) {
            let shape = shape(p);
            let site = self.reified_operands.order.natives.entry(span.start);
            let site = site.or_insert(OrderShape::Unknown);
            *site = merge(site.clone(), shape);
            return;
        }
        let shapes: Vec<_> = bounds
            .iter()
            .filter(|(_, b)| self.means_ordered(b))
            .map(|(p, _)| shape(p))
            .collect();
        if shapes.is_empty() {
            return;
        }
        let site = self.reified_operands.order.calls.entry(span.start);
        let site = site.or_insert_with(|| vec![OrderShape::Unknown; shapes.len()]);
        for (old, new) in site.iter_mut().zip(shapes) {
            *old = merge(old.clone(), new);
        }
    }

    /// Record an ordering operator over two `ty`s that PHP's own operator would get wrong: a decimal,
    /// and a type parameter, which may stand for a string.
    pub(super) fn record_order_operator(&mut self, ty: &Ty, span: Span) {
        let shape = self.order_shape(ty);
        if matches!(shape, OrderShape::Plain) && !ty_has_param(ty) {
            return;
        }
        let site = self.reified_operands.order.operators.entry(span.start);
        let site = site.or_insert(OrderShape::Unknown);
        *site = merge(site.clone(), shape);
    }

    /// `E-BOUND-AS-TYPE`: a compiler-known bound used where a type or an interface goes.
    pub(super) fn bound_as_type(&mut self, name: &str, span: Span) -> Ty {
        self.err_coded(
            span,
            format!("`{name}` is a bound, not a type: it can only follow a type parameter"),
            "E-BOUND-AS-TYPE",
            Some(format!("write `<T: {name}>` and use `T`")),
        )
    }

    /// Refuse a class or an interface built on a compiler-known bound.
    pub(super) fn check_bound_heirs(&mut self, program: &Program) {
        use crate::ast::Item;
        for item in &program.items {
            let (names, span) = match item {
                Item::Class(c) => (&c.implements, c.span),
                Item::Interface(i) => (&i.extends, i.span),
                Item::Function(_) | Item::Enum(_) | Item::Trait(_) | Item::Test { .. } => continue,
                crate::item_leaves!() => continue,
            };
            for name in names {
                if self.is_known_bound(name) {
                    self.bound_as_type(name, span);
                }
            }
        }
    }

    /// `E-BOUND-FN-VALUE`: a function type carries no bounds, so a call of the value could bind the
    /// parameter to a type that has no order.
    pub(super) fn refuse_bounded_fn_value(
        &mut self,
        name: &str,
        bounds: &[(String, String)],
        span: Span,
    ) -> bool {
        let Some((p, b)) = bounds.iter().find(|(_, b)| self.is_known_bound(b)).cloned() else {
            return false;
        };
        self.err_coded(
            span,
            format!("`{name}` cannot be used as a value: a function type does not carry its bound `{p}: {b}`"),
            "E-BOUND-FN-VALUE",
            Some("call it directly, or wrap the call in a lambda whose parameter types are known".into()),
        );
        true
    }
}
