//! Which code a call can run, by name: whether a call through an heir of a generic class ever comes to
//! the place where its answer is missing (`heir_bounds`). A name stands for every method, hook,
//! constructor and function that has it, so the answer errs on the side of "yes".

use super::key_carry::CarryId;
use super::rewrite_pipe::walk::{vblock, vexpr, Visit};
use crate::ast::{ClassMember, Expr, Item, Program, Stmt};
use std::collections::{HashMap, HashSet};

/// The name all constructors and field initializers go by.
const CONSTRUCTOR: &str = "constructor";

pub(super) enum Body<'a> {
    Block(&'a mut [Stmt]),
    Expr(&'a mut Expr),
}

impl Body<'_> {
    pub(super) fn walk(self, v: &mut impl Visit) {
        match self {
            Body::Block(b) => vblock(b, false, v),
            Body::Expr(e) => vexpr(e, false, v),
        }
    }
}

/// Where a piece of code stands.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    /// What a call or an access that runs it names.
    pub(super) name: &'a str,
    /// The function's or method's `Span.start`.
    pub(super) function: Option<usize>,
    pub(super) class: Option<&'a str>,
}

/// Hand each piece of code of the program to `f`.
pub(super) fn each_body(program: &mut Program, f: &mut dyn FnMut(Place, Body)) {
    for item in &mut program.items {
        match item {
            Item::Function(d) => {
                let at = Place {
                    name: &d.name,
                    function: Some(d.span.start),
                    class: None,
                };
                f(at, Body::Block(&mut d.body));
            }
            Item::Class(c) => members(&mut c.members, Some(&c.name), f),
            Item::Trait(t) => members(&mut t.members, None, f),
            Item::Test { body, .. } => {
                let at = Place {
                    name: "test",
                    function: None,
                    class: None,
                };
                f(at, Body::Block(body));
            }
            Item::Enum(_) | Item::Interface(_) => {}
            crate::item_leaves!() => {}
        }
    }
}

fn members(members: &mut [ClassMember], class: Option<&str>, f: &mut dyn FnMut(Place, Body)) {
    for m in members {
        let at = |name| Place {
            name,
            function: None,
            class,
        };
        match m {
            ClassMember::Method(d) => {
                let function = Some(d.span.start);
                let at = Place {
                    function,
                    ..at(&d.name)
                };
                f(at, Body::Block(&mut d.body));
            }
            ClassMember::Constructor { body, .. } => f(at(CONSTRUCTOR), Body::Block(body)),
            ClassMember::Field { init, .. } => {
                if let Some(e) = init {
                    f(at(CONSTRUCTOR), Body::Expr(e));
                }
            }
            ClassMember::Hook { name, get, set, .. } => {
                if let Some(g) = get {
                    f(at(name), Body::Expr(g));
                }
                if let Some((_, body)) = set {
                    f(at(name), Body::Block(body));
                }
            }
        }
    }
}

/// The names an expression mentions.
fn names(e: &Expr, add: &mut impl FnMut(&str)) {
    match e {
        Expr::Ident(n, _) | Expr::Member { name: n, .. } | Expr::ParentCall { method: n, .. } => {
            add(n)
        }
        Expr::CloneWith { fields, .. } => fields.iter().for_each(|(n, _)| add(n)),
        _ => {}
    }
}

/// The names each body mentions, and those the calls at some sites do.
#[derive(Default)]
pub(super) struct Reach {
    from: HashMap<String, HashSet<String>>,
    sites: HashMap<usize, HashSet<String>>,
    classes: HashSet<String>,
    /// A body that needs the answer for a type parameter of its class: the parameter, the body's name,
    /// and the callee's parameter it is needed for, if a call only passes it on.
    pub(super) needs: Vec<(CarryId, String, Option<CarryId>)>,
}

impl Reach {
    /// `sites`: the `Span.start`s the program is asked about; `forwards`: those that run a constructor.
    pub(super) fn of(
        program: &mut Program,
        sites: &HashSet<usize>,
        forwards: &HashSet<usize>,
    ) -> Reach {
        let mut reach = Reach::default();
        let runs = |at: &usize| (*at, HashSet::from([CONSTRUCTOR.to_string()]));
        reach.sites.extend(forwards.iter().map(runs));
        for item in &program.items {
            if let Item::Class(c) = item {
                reach.classes.insert(c.name.clone());
            }
        }
        each_body(program, &mut |at, body| {
            let from = reach.from.entry(at.name.to_string()).or_default();
            body.walk(&mut |e: &mut Expr| {
                names(e, &mut |n| {
                    from.insert(n.to_string());
                });
                let (site, callee) = match &*e {
                    Expr::Call { callee, span, .. } => (span.start, &**callee),
                    Expr::ParentCall { span, .. } | Expr::Member { span, .. } => (span.start, &*e),
                    _ => return,
                };
                if sites.contains(&site) {
                    let at = reach.sites.entry(site).or_default();
                    names(callee, &mut |n| {
                        at.insert(n.to_string());
                    });
                }
            });
        });
        reach
    }

    /// Whether what stands at `site` can run a body that `needed` picks out. "Yes" for a site the
    /// program no longer has.
    pub(super) fn runs(&self, site: usize, needed: impl Fn(&str) -> bool) -> bool {
        let Some(first) = self.sites.get(&site) else {
            return true;
        };
        let mut open: Vec<&str> = first.iter().map(String::as_str).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(name) = open.pop() {
            let name = match self.classes.contains(name) {
                true => CONSTRUCTOR,
                false => name,
            };
            if !seen.insert(name) {
                continue;
            }
            if needed(name) {
                return true;
            }
            open.extend(
                self.from
                    .get(name)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
        }
        false
    }
}
