//! What the keys of a map are, recorded for the PHP leg (GENERIC-STRING-KEY-INT-PHP).
//!
//! PHP stores the key `"10"` as the int `10` and `true` as `1`, and nothing at run time says which it
//! was. Where a key comes back out (`Map.keys`, `Map.entries`, `for (K k, V v in m)`) the checker knows
//! the key's type, and records it per site; inside a generic body that is a type parameter, so each
//! generic call records what it binds its callee's parameters to. `key_witness` threads the answer into
//! the PHP program, where some key read needs it. The native legs keep a key's kind in the value.

use super::*;
use crate::native::bounds::{EQUATED, KEY_READ};

/// A type parameter of one declaration: the `Span.start` of the declaration, and the name.
pub type CarryId = (usize, String);

/// What a key read at one site, or bound to a type parameter by one call, is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyShape {
    /// No type was inferred (an argument that is an error or never returns), so no value arrives.
    Unknown,
    /// What PHP gives back as it was: an `int`, or a type that is no key at all.
    Same,
    Str,
    Bool,
    /// As the caller of the declaration that binds this type parameter says.
    Param(String),
    /// One site checked twice with two answers.
    Conflict,
}

/// Sites are keyed by `Span.start`.
#[derive(Debug, Default, Clone)]
pub struct KeyFacts {
    /// A call of `Map.keys` or `Map.entries`, or a two-binding `for`.
    pub reads: HashMap<usize, KeyShape>,
    /// A generic call or construction: what it binds each type parameter of its callee to.
    pub calls: HashMap<usize, Vec<(CarryId, KeyShape)>>,
    /// A generic function or method: its type parameters, and a static's class's after them.
    pub functions: HashMap<usize, Vec<CarryId>>,
    pub classes: HashMap<String, Vec<CarryId>>,
    /// An instance method and the position of a type parameter: every one of that name, since a call
    /// through one may run another.
    pub families: HashMap<(String, usize), Vec<CarryId>>,
}

pub(super) fn merge(old: &KeyShape, new: KeyShape) -> KeyShape {
    match (old, new) {
        (KeyShape::Unknown, x) => x,
        (x, KeyShape::Unknown) => x.clone(),
        (x, y) if *x == y => y,
        _ => KeyShape::Conflict,
    }
}

/// The bound that only names the parameter a call binds. No declaration can spell it.
const CARRIED: &str = "Core.Bound.Key carried by ";

/// One [`CARRIED`] pair for each type parameter of the declaration at `decl`, to stand among the
/// bounds of its signature: every route to a generic call hands those to `record_order_call`.
pub(super) fn carried(params: &[String], decl: Span) -> Vec<(String, String)> {
    let pair = |p: &String| (p.clone(), format!("{CARRIED}{}", decl.start));
    params.iter().map(pair).collect()
}

pub(super) fn carried_by(bound: &str) -> Option<usize> {
    bound.strip_prefix(CARRIED)?.parse().ok()
}

/// Whether `bound` only says what a value is used for, and asks nothing of the type.
pub(super) fn is_carried(bound: &str) -> bool {
    bound == KEY_READ || bound == EQUATED || bound.starts_with(CARRIED)
}

impl Checker {
    /// What a signature says of its type parameters: the written bounds, and the [`CARRIED`] pairs.
    pub(super) fn signature_bounds(f: &crate::ast::FunctionDecl) -> Vec<(String, String)> {
        let mut bounds = f.type_param_bounds.clone();
        bounds.extend(carried(&f.type_params, f.span));
        bounds
    }

    /// Note the type parameters of every declaration that has code.
    pub(super) fn collect_key_facts(&mut self, program: &Program) {
        use crate::ast::{ClassMember, Item, Modifier};
        let ids = |params: &[String], decl: Span| -> Vec<CarryId> {
            params.iter().map(|p| (decl.start, p.clone())).collect()
        };
        let mut facts = KeyFacts::default();
        for item in &program.items {
            let (members, class) = match item {
                Item::Function(f) => {
                    let own = ids(&f.type_params, f.span);
                    facts.functions.insert(f.span.start, own);
                    continue;
                }
                Item::Class(c) => (&c.members, ids(&c.type_params, c.span)),
                Item::Trait(t) => (&t.members, Vec::new()),
                Item::Interface(_) | Item::Enum(_) | Item::Test { .. } => continue,
                crate::item_leaves!() => continue,
            };
            for m in members {
                let ClassMember::Method(f) = m else { continue };
                let mut own = ids(&f.type_params, f.span);
                if f.modifiers.contains(&Modifier::Static) {
                    let free = |(_, p): &&CarryId| !f.type_params.contains(p);
                    own.extend(class.iter().filter(free).cloned());
                } else {
                    for (at, id) in own.iter().enumerate() {
                        let family = facts.families.entry((f.name.clone(), at));
                        family.or_default().push(id.clone());
                    }
                }
                facts.functions.insert(f.span.start, own);
            }
            if let (Item::Class(c), false) = (item, class.is_empty()) {
                facts.classes.insert(c.name.clone(), class);
            }
        }
        facts.functions.retain(|_, own| !own.is_empty());
        let parents = program.items.iter().filter_map(|it| match it {
            Item::Class(c) => Some(&c.extends),
            _ => None,
        });
        let mut parents = parents.flatten();
        self.reified_operands.heirs.any = parents.any(|p| facts.classes.contains_key(p));
        self.reified_operands.keys = facts;
    }

    pub(super) fn key_shape(ty: &Ty) -> KeyShape {
        match ty {
            Ty::String => KeyShape::Str,
            Ty::Bool => KeyShape::Bool,
            Ty::Param(p) => KeyShape::Param(p.clone()),
            Ty::Error | Ty::Never | Ty::Unknown => KeyShape::Unknown,
            _ => KeyShape::Same,
        }
    }

    /// Record the keys a site gives to the program: `ty` is their type.
    pub(super) fn record_key_read(&mut self, ty: Option<&Ty>, span: Span) {
        let shape = ty.map_or(KeyShape::Unknown, Self::key_shape);
        let reads = &mut self.reified_operands.keys.reads;
        let site = reads.entry(span.start).or_insert(KeyShape::Unknown);
        *site = merge(site, shape);
    }

    /// Record what a call binds, from the [`CARRIED`] pairs and the [`KEY_READ`] among `bounds`.
    pub(super) fn record_key_call(
        &mut self,
        bounds: &[(String, String)],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        if let Some((p, _)) = bounds.iter().find(|(_, b)| b == KEY_READ) {
            self.record_key_read(theta.get(p), span);
        }
        if let Some(ty) = bounds.iter().find(|(_, b)| b == EQUATED) {
            if let Some(ty) = theta.get(&ty.0) {
                self.record_equal(ty, span);
            }
        }
        self.record_dump_call(bounds, theta, span);
        let shape = |p: &String| theta.get(p).map_or(KeyShape::Unknown, Self::key_shape);
        let binds: Vec<(CarryId, KeyShape)> = bounds
            .iter()
            .filter_map(|(p, b)| Some(((carried_by(b)?, p.clone()), shape(p))))
            .collect();
        if binds.is_empty() {
            return;
        }
        let site = self.reified_operands.keys.calls.entry(span.start);
        let site = site.or_default();
        let same = site.len() == binds.len() && site.iter().zip(&binds).all(|(a, b)| a.0 == b.0);
        if !same {
            *site = binds; // the first visit
            return;
        }
        for (old, (_, new)) in site.iter_mut().zip(binds) {
            old.1 = merge(&old.1, new);
        }
    }
}
