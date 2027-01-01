//! Which code a call can run, by name: whether a call through an heir of a generic class ever comes to
//! the place where its answer is missing (`heir_bounds`). A name stands for every method, hook,
//! constructor and function that has it, so the answer errs on the side of "yes".

use super::key_carry::CarryId;
use super::rewrite_pipe::walk::{vblock, vexpr, Visit};
use crate::ast::{ClassMember, Expr, Item, Program, Stmt};
use std::collections::{HashMap, HashSet};

/// The name all constructors and field initializers go by.
const CONSTRUCTOR: &str = "constructor";

/// The name `this` goes by.
const THIS: &str = "this";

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
    /// and what it is needed for.
    pub(super) needs: Vec<(CarryId, String, Use)>,
}

/// What a body needs the answer for a type parameter for.
pub(super) enum Use {
    Read,
    /// To tell a generic function or a class it makes an instance of.
    Callee(CarryId),
    /// To tell the code of a parent.
    Parent(CarryId),
}

/// Writes down what one body mentions.
struct Mentions<'a> {
    from: &'a mut HashSet<String>,
    asked: &'a HashSet<usize>,
    sites: &'a mut HashMap<usize, HashSet<String>>,
    /// How often it says `this`, but to set a field of it.
    this: usize,
}

impl Visit for Mentions<'_> {
    fn expr(&mut self, e: &mut Expr) {
        names(e, &mut |n| {
            self.from.insert(n.to_string());
        });
        let (site, callee) = match &*e {
            Expr::This(_) => return self.this += 1,
            Expr::Call { callee, span, .. } => (span.start, &**callee),
            Expr::ParentCall { span, .. } | Expr::Member { span, .. } => (span.start, &*e),
            _ => return,
        };
        if self.asked.contains(&site) {
            let at = self.sites.entry(site).or_default();
            names(callee, &mut |n| {
                at.insert(n.to_string());
            });
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        if let Stmt::Assign { target, .. } = s {
            let field =
                matches!(target, Expr::Member { object, .. } if matches!(**object, Expr::This(_)));
            self.this -= usize::from(field);
        }
    }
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
            let mut mentions = Mentions {
                from: reach.from.entry(at.name.to_string()).or_default(),
                asked: sites,
                sites: &mut reach.sites,
                this: 0,
            };
            body.walk(&mut mentions);
            if mentions.this > 0 {
                mentions.from.insert(THIS.to_string());
            }
        });
        reach
    }

    /// The names of the bodies that run one `needed` picks out, or call one that does.
    pub(super) fn to(&self, needed: impl Fn(&str) -> bool) -> HashSet<&str> {
        let mut by: HashMap<&str, Vec<&str>> = HashMap::new();
        for (from, names) in &self.from {
            for name in names {
                by.entry(self.body(name)).or_default().push(from);
            }
        }
        let bodies = self.from.keys().map(String::as_str);
        let mut open: Vec<&str> = bodies.filter(|name| needed(name)).collect();
        let mut found = HashSet::new();
        while let Some(name) = open.pop() {
            if found.insert(name) {
                open.extend(by.get(name).into_iter().flatten());
            }
        }
        found
    }

    /// Whether what stands at `site` can run a body of `found`. "Yes" for a site the program no longer has.
    pub(super) fn runs(&self, site: usize, found: &HashSet<&str>) -> bool {
        let Some(first) = self.sites.get(&site) else {
            return true;
        };
        first.iter().any(|name| found.contains(self.body(name)))
    }

    /// Whether the body `name` can read what its instance holds.
    pub(super) fn asks_this(&self, name: &str) -> bool {
        self.from
            .get(name)
            .is_some_and(|names| names.contains(THIS))
    }

    /// The name of the body that a mention of `name` runs.
    fn body<'a>(&self, name: &'a str) -> &'a str {
        match self.classes.contains(name) {
            true => CONSTRUCTOR,
            false => name,
        }
    }
}
