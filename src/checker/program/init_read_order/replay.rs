//! The replay of one class's construction for `E-INIT-READ-BEFORE-SET` (split from `mod.rs`,
//! Invariant 13): what is set at each initializer, following the constructor lowering's own facts.

use super::called::Follow;
use crate::ast::{any_expr_in, any_expr_in_stmts, Expr};
use crate::checker::inline_parent_ctor::snap::{plan_owners, Snap};
use crate::checker::inline_parent_ctor::synth::is_promoted;
use crate::checker::inline_parent_ctor::{body_forwards_of, Forward};
use crate::checker::program::walk::field_init_forbidden_ref;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

/// The deepest constructor nesting the replay follows (a well-typed program's plan is acyclic; this
/// only bounds the walk if it were not).
const MAX_DEPTH: usize = 64;

/// One rejected read: `owner`'s initializer of `field` reads `read`.
pub(super) struct Hit {
    pub(super) owner: String,
    pub(super) field: String,
    pub(super) read: String,
}

/// The member names of one class's lineage the replay judges by.
pub(super) struct Lineage {
    /// Every stored instance field (declared, a trait's, or a promoted parameter).
    pub(super) fields: HashSet<String>,
    /// The `mutable` ones among them: what code nobody can follow may set.
    pub(super) mutable: HashSet<String>,
    /// The hooked names: reading or writing one runs the hook's code with `this`.
    pub(super) hooks: HashSet<String>,
    /// The code behind each method and hook the constructed class runs, where it can be followed.
    pub(super) called: super::called::Called,
    /// The classes the constructed instance is (`Checker::this_pattern_types`): what a struct
    /// pattern over `this` in an initializer can match.
    pub(super) this_types: HashSet<String>,
}

/// The replay of one class's construction.
pub(super) struct Sim<'a> {
    snap: &'a Snap,
    lin: &'a Lineage,
    /// The fields set so far.
    set: HashSet<String>,
    /// The replay passed its depth bound: nothing more is judged.
    unknown: bool,
    hits: Vec<Hit>,
    depth: usize,
}

impl<'a> Sim<'a> {
    pub(super) fn new(snap: &'a Snap, lin: &'a Lineage) -> Self {
        Sim {
            snap,
            lin,
            set: HashSet::new(),
            unknown: false,
            hits: Vec::new(),
            depth: 0,
        }
    }

    /// Replay `new class(…)` and return every rejected read.
    pub(super) fn run(mut self, class: &str) -> Vec<Hit> {
        self.construct(class);
        self.hits
    }

    /// `new class(…)`: set the chain's constants, promote the plan's parameters, run the class's
    /// chain, then each plan body.
    fn construct(&mut self, class: &str) {
        self.set.extend(self.snap[class].constants.iter().cloned());
        let owners = plan_owners(class, self.snap);
        self.promote(&owners);
        let chain = self.snap[class].init_chain.clone();
        self.init(&chain);
        for o in &owners {
            self.body(o);
        }
    }

    /// Promote the owners' parameters; one with a hooked name is written through the set hook
    /// (DEC-571), whose code runs.
    fn promote(&mut self, owners: &[String]) {
        let snap = self.snap;
        for o in owners {
            if let Some((params, _)) = &snap[o.as_str()].own_ctor {
                for p in params.iter().filter(|p| is_promoted(p)) {
                    if self.lin.hooks.contains(&p.name) {
                        self.set.extend(Follow::new(self.lin).name(&p.name));
                    }
                    self.set.insert(p.name.clone());
                }
            }
        }
    }

    /// Run each class's initializer set, in order, judging each read against what is set.
    fn init(&mut self, classes: &[String]) {
        let snap = self.snap;
        for k in classes {
            let Some(c) = snap.get(k) else { continue };
            for (field, e) in &c.field_inits {
                if !self.unknown {
                    // A call may run first (`this.m() + this.f`): count what it sets.
                    self.set.extend(Follow::new(self.lin).expr(e));
                    let unset = self.lin.fields.difference(&self.set).cloned().collect();
                    if let Some(read) = field_init_forbidden_ref(e, &unset, &self.lin.this_types) {
                        self.hits.push(Hit {
                            owner: k.clone(),
                            field: field.clone(),
                            read,
                        });
                    }
                }
                // A hooked name is written through its set hook (DEC-571), after the value is read.
                if self.lin.hooks.contains(field) {
                    self.set.extend(Follow::new(self.lin).name(field));
                }
                self.set.insert(field.clone());
            }
        }
    }

    /// Run `owner`'s constructor body statement by statement. A forward that is a direct statement
    /// runs in line; one nested in a branch, loop or `try` runs with the fields its statement names
    /// counted as set, and what it sets stays set (it may run, so no later read is rejected for it).
    fn body(&mut self, owner: &str) {
        if self.depth >= MAX_DEPTH {
            self.unknown = true;
            return;
        }
        let Some((_, stmts)) = self.snap.get(owner).and_then(|c| c.own_ctor.clone()) else {
            return;
        };
        self.depth += 1;
        let forwards = body_forwards_of(&stmts, owner, self.snap);
        for s in &stmts {
            if self.unknown {
                break;
            }
            let one = std::slice::from_ref(s);
            let inside: Vec<usize> = body_forwards_of(one, owner, self.snap)
                .iter()
                .map(|f| f.at)
                .collect();
            let named = this_fields(one);
            // Applied before the statement's forwards: a call in a forward's arguments runs first
            // (`parent.constructor(this.h())`), and counting it early only rejects less.
            self.set.extend(Follow::new(self.lin).anywhere(one));
            for f in forwards.iter().filter(|f| inside.contains(&f.at)) {
                if !f.direct {
                    self.set.extend(named.iter().cloned());
                }
                self.forward(f);
            }
            self.set.extend(named);
        }
        self.depth -= 1;
    }

    /// One `parent.constructor(…)`: promote the target's plan parameters, run the target's chain and
    /// the ancestors this forward initializes besides it, then the target's plan bodies.
    fn forward(&mut self, f: &Forward) {
        if self.unknown {
            return;
        }
        let owners = plan_owners(&f.target, self.snap);
        self.promote(&owners);
        let mut classes = self
            .snap
            .get(&f.target)
            .map(|c| c.init_chain.clone())
            .unwrap_or_default();
        classes.extend(f.skipped.iter().cloned());
        self.init(&classes);
        for o in &owners {
            self.body(o);
        }
    }
}

/// A walk over some code with a node predicate ([`any_expr_in`] or [`any_expr_in_stmts`]).
pub(super) type Walk<'w> = &'w dyn Fn(&dyn Fn(&Expr) -> bool) -> bool;

/// The members of `this` whose code the walked code runs: a method call on it, a read or write of a
/// hooked name. `None` when `this` reaches code no name tells: `parent.m(…)`, a lambda that captures
/// it, or `this` used other than as the receiver of a field, a hook or a call.
pub(super) fn escapes(walk: Walk, hooks: &HashSet<String>) -> Option<Vec<String>> {
    let (bare, receiver, lost) = (Cell::new(0usize), Cell::new(0usize), Cell::new(false));
    let names = RefCell::new(Vec::new());
    walk(&|e| {
        match e {
            Expr::This(_) => bare.set(bare.get() + 1),
            Expr::Member { object, name, .. } if matches!(**object, Expr::This(_)) => {
                receiver.set(receiver.get() + 1);
                if hooks.contains(name) {
                    names.borrow_mut().push(name.clone());
                }
            }
            Expr::Call { callee, .. } => {
                if let Expr::Member { object, name, .. } = &**callee {
                    if matches!(**object, Expr::This(_)) {
                        names.borrow_mut().push(name.clone());
                    }
                }
            }
            Expr::ParentCall { method, .. } if method != "constructor" => lost.set(true),
            Expr::Lambda { .. } if any_expr_in(e, &|x| matches!(x, Expr::This(_))) => {
                lost.set(true)
            }
            // `match (this)` whose arms never bind `this` itself only reads fields through struct
            // patterns (judged as reads, INIT-READ-VIA-STRUCT-PATTERN): count its scrutinee like a
            // receiver, so it is not an escape. A `R r` or `Type t` arm hands `this` on: an escape.
            Expr::Match {
                scrutinee, arms, ..
            } if matches!(**scrutinee, Expr::This(_))
                && arms.iter().all(|a| {
                    !matches!(
                        a.pattern,
                        crate::ast::Pattern::Binding { .. }
                            | crate::ast::Pattern::Type {
                                binding: Some(_),
                                ..
                            }
                    )
                }) =>
            {
                receiver.set(receiver.get() + 1)
            }
            _ => {}
        }
        false
    });
    let lost = lost.get() || bare.get() > receiver.get();
    (!lost).then(|| names.into_inner())
}

/// Every field the statements name as `this.f` (read or written).
fn this_fields(stmts: &[crate::ast::Stmt]) -> Vec<String> {
    let out = RefCell::new(Vec::new());
    any_expr_in_stmts(stmts, &|e| {
        if let Expr::Member { object, name, .. } = e {
            if matches!(**object, Expr::This(_)) {
                out.borrow_mut().push(name.clone());
            }
        }
        false
    });
    out.into_inner()
}
