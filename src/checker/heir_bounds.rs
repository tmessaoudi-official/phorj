//! The type parameters a class takes over from a generic parent, and what they cost the PHP leg.
//!
//! `class Sub extends Sorter` cannot say what `T` is, so a call of an inherited method binds it anew,
//! as a generic method's. The parent's bounds hold there too. The PHP leg cannot follow: what the
//! order of a value or the keys of a map need is kept in the instance, and no constructor call names
//! this `T`. Such a call is recorded, and `order_witness` and `key_witness` refuse the program where
//! the answer would be needed.

pub(super) mod loose;

use super::dump_witness::Dumped;
use super::key_carry::{self, CarryId, KeyShape};
use super::order_bound::{self, OrderShape};
use super::*;
use crate::ast::{ClassDecl, ClassMember, CtorParam, Expr, MemberSep, Modifier, Stmt, Type};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The bound of a parent's type parameter at a call through a class that extends it.
const HEIR: &str = "of a parent: ";

/// `bound` as its class wrote it.
pub(super) fn written(bound: &str) -> &str {
    bound.strip_prefix(HEIR).unwrap_or(bound)
}

/// What each call through an heir of a generic class binds the parent's type parameters to, by the
/// call's `Span.start`.
#[derive(Debug, Default, Clone)]
pub struct HeirFacts {
    pub order: BTreeMap<(usize, String), OrderShape>,
    pub keys: BTreeMap<(usize, CarryId), KeyShape>,
    pub dumps: BTreeMap<(usize, CarryId), Dumped>,
    /// The `parent.constructor(…)` calls: the constructor stands in their place by the time this is read.
    pub forwards: HashSet<usize>,
    /// Some class extends a generic one: nothing else here is recorded where none does.
    pub any: bool,
    /// The classes and interfaces a method, a hook or a constructor is reached through, where the instance
    /// may be of such a class.
    pub through: HashMap<usize, BTreeSet<String>>,
    pub loose: loose::Loose,
}

/// The refusal: PHP would have to be told in the constructor call what `param` is.
pub(super) fn untold(param: &str, what: &str) -> String {
    format!(
        "transpile error: a generic class is not told what its `{param}` is by a class that extends it, and \
         {what}: call the method on the generic class, or make it a generic method"
    )
}

impl Checker {
    /// The class that declares the method `name` of `cls`.
    pub(super) fn method_owner(&self, cls: &str, name: &str) -> Option<&str> {
        let info = self.classes.get(cls)?;
        Some(&*info.method_vis.get(name)?.1)
    }

    /// The bounds of the type parameters `cls` takes over with its method `name`, but for those the
    /// method declares itself. One `cls` does not declare goes by its dropped name.
    pub(super) fn heir_bounds(&self, cls: &str, name: &str) -> Vec<(String, String)> {
        let Some(owner) = self.method_owner(cls, name).filter(|o| *o != cls) else {
            return Vec::new();
        };
        self.bounds_of_owner(owner, cls, name, cls)
    }

    /// The bounds the class that wrote `cls`'s method `name` gives its type parameters, as they are written, under
    /// the names `heir` has for them.
    pub(super) fn taken_bounds(&self, cls: &str, name: &str, heir: &str) -> Vec<(String, String)> {
        let owner = self.method_owner(cls, name).filter(|o| *o != heir);
        let bounds = owner.map(|owner| self.bounds_of_owner(owner, cls, name, heir));
        let bounds = bounds.into_iter().flatten();
        bounds.map(|(p, b)| (p, written(&b).to_string())).collect()
    }

    /// The bounds `owner` gives its own type parameters as `heir` takes them over, but for those the method
    /// `name` of `cls` declares.
    fn bounds_of_owner(
        &self,
        owner: &str,
        cls: &str,
        name: &str,
        heir: &str,
    ) -> Vec<(String, String)> {
        let kept = self.kept_params(heir, owner);
        let bounds = self.type_decl_bounds.get(owner).into_iter().flatten();
        let sigs = self.classes.get(cls).and_then(|c| c.methods.get(name));
        let own = |p: &String| {
            let mut sigs = sigs.into_iter().flatten();
            sigs.any(|s| s.type_params.contains(p))
        };
        bounds
            .filter(|(p, _)| !own(p))
            .map(|(p, b)| {
                let p = match kept.contains(p) {
                    true => p.clone(),
                    false => dropped_params::dropped_name(p),
                };
                (p, format!("{HEIR}{b}"))
            })
            .collect()
    }

    /// Record `parent.name(…)`, which runs the method of `owner`.
    pub(super) fn record_parent_call(
        &mut self,
        owner: &str,
        name: &str,
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        let heir = self.cur_class.clone();
        if let Some(cls) = &heir {
            self.note_receiver(cls, span);
        }
        self.record_taken(heir.as_deref().unwrap_or(owner), owner, name, theta, span);
    }

    /// Record a use of the member `name` of `owner` in an instance of `heir`. A type parameter of `owner`
    /// that `theta` does not bind is the one of that name in `heir`, or none the code around knows.
    fn record_taken(
        &mut self,
        heir: &str,
        owner: &str,
        name: &str,
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        let bounds = self.bounds_of_owner(owner, owner, name, heir);
        let mut bound: HashMap<String, Ty> = theta.clone();
        for (p, _) in &bounds {
            bound
                .entry(p.clone())
                .or_insert_with(|| Ty::Param(p.clone()));
        }
        self.record_heir_call(&bounds, &bound, span);
    }

    /// Record what stands at `span` in code of, or outside, `cls`: an access to a hook, or a call of a
    /// constructor, that some ancestor of `cls` may have declared.
    pub(super) fn record_ancestors(&mut self, cls: &str, theta: &HashMap<String, Ty>, span: Span) {
        self.note_receiver(cls, span);
        self.record_above(cls, cls, theta, span);
    }

    /// Record what an instance of `heir` runs at `span` of the ancestors of `cls`, a class above it or its own.
    pub(super) fn record_above(
        &mut self,
        cls: &str,
        heir: &str,
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        for up in self.parent_mro.get(cls).cloned().unwrap_or_default() {
            if up != cls && self.type_decl_bounds.contains_key(&up) {
                if let Some(cls) = self.cur_class.clone() {
                    self.note_receiver(&cls, span);
                }
                self.record_taken(heir, &up, "", theta, span);
            }
        }
    }

    /// Note that what stands at `span` runs code of an instance of `cls`. One of a generic class was made
    /// where its type parameters are known, so it is of no class that says nothing of them.
    pub(super) fn note_receiver(&mut self, cls: &str, span: Span) {
        let generic = |c: &str| self.type_decl_bounds.contains_key(c);
        let mut above = self.parent_mro.get(cls).into_iter().flatten();
        if self.reified_operands.heirs.any && (!generic(cls) || above.any(|up| generic(up))) {
            let through = &mut self.reified_operands.heirs.through;
            through.entry(span.start).or_default().insert(cls.into());
        }
    }

    /// Record what the call at `span` binds the taken-over type parameters among `bounds` to.
    pub(super) fn record_heir_call(
        &mut self,
        bounds: &[(String, String)],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        for (p, bound) in bounds {
            let (Some(bound), Some(ty)) = (bound.strip_prefix(HEIR), theta.get(p)) else {
                continue;
            };
            if let Some(decl) = key_carry::carried_by(bound) {
                let shape = Self::key_shape(ty);
                let p = dropped_params::declared_name(p);
                let site = (span.start, (decl, p.to_string()));
                let keys = &mut self.reified_operands.heirs.keys;
                let known = keys.entry(site).or_insert(KeyShape::Unknown);
                *known = key_carry::merge(known, shape);
                let new = self.dumped(Some(ty));
                let dumps = &mut self.reified_operands.heirs.dumps;
                let known = dumps.entry((span.start, (decl, p.to_string())));
                known.or_insert_with(|| new.clone()).merge(new);
            } else if self.means_ordered(bound) {
                let shape = self.order_shape(ty);
                // A class that says nothing of its parent's type parameters has none to name.
                let params = &self.active_type_params;
                if shape.params().iter().any(|p| !params.contains(p)) {
                    continue;
                }
                let order = &mut self.reified_operands.heirs.order;
                let p = dropped_params::declared_name(p);
                let known = order.entry((span.start, p.to_string()));
                let known = known.or_insert(OrderShape::Unknown);
                *known = order_bound::merge(known.clone(), shape);
            }
        }
    }
}

/// Whether [`keep_in_fields`] can serve `c`: a constructor written into a class that inherits one would
/// hide it.
pub(super) fn can_keep(c: &ClassDecl, ctor_traits: &[String]) -> bool {
    let is_ctor = |m: &ClassMember| matches!(m, ClassMember::Constructor { .. });
    c.members.iter().any(is_ctor)
        || (c.extends.is_empty() && !c.uses.iter().any(|u| ctor_traits.contains(&u.name)))
}

/// Give `c` a private field for each name, `false` until its constructor is told more: an heir's own
/// constructor may never run this one.
pub(super) fn keep_in_fields(
    c: &mut ClassDecl,
    names: Vec<String>,
    ctor_traits: &[String],
) -> Result<(), String> {
    let made = Span {
        start: usize::MAX,
        len: 0,
        line: 0,
        col: 0,
    };
    if names.is_empty() {
        return Ok(());
    }
    let is_ctor = |m: &ClassMember| matches!(m, ClassMember::Constructor { .. });
    if !c.members.iter().any(is_ctor) {
        if !can_keep(c, ctor_traits) {
            return Err(format!(
                "transpile error: PHP has to be told what the type parameter of `{}` is, and the class \
                 inherits its constructor: declare the constructor in the class",
                c.name
            ));
        }
        c.members.push(ClassMember::Constructor {
            modifiers: Vec::new(),
            params: Vec::new(),
            throws: Vec::new(),
            body: Vec::new(),
            span: made,
        });
    }
    let unsaid = || Expr::Bool(false, made);
    let mut fields = Vec::new();
    for m in &mut c.members {
        let ClassMember::Constructor { params, body, .. } = m else {
            continue;
        };
        for (at, name) in names.iter().enumerate() {
            let ty = Type::Erased(made, None);
            fields.push(ClassMember::Field {
                modifiers: vec![Modifier::Private, Modifier::Mutable],
                ty: ty.clone(),
                name: name.clone(),
                init: Some(unsaid()),
                span: made,
            });
            params.push(CtorParam {
                modifiers: Vec::new(),
                ty,
                name: name.clone(),
                default: Some(Box::new(unsaid())),
                span: made,
            });
            let field = Expr::Member {
                object: Box::new(Expr::This(made)),
                name: name.clone(),
                safe: false,
                sep: MemberSep::Dot,
                span: made,
            };
            let keep = Stmt::Assign {
                target: field,
                value: Expr::Ident(name.clone(), made),
                compound: None,
                span: made,
            };
            body.insert(at, keep);
        }
    }
    c.members.extend(fields);
    Ok(())
}
