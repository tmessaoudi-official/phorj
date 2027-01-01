//! What of the project answers a call the draft writes on its subject, `subject.name(rest)`: a method of the
//! subject's class first, then a function of the draft's package that takes that many arguments, and phorj's own
//! function last (`checker::calls::ufcs`).

use super::own::{Known, Own};
use super::*;

/// Where the draft of a file lands.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Home {
    namespace: Vec<String>,
    /// Whether the file has statements of its own: one such file becomes `package Main`, and the others stay in the
    /// package of their namespace.
    entry: bool,
}

impl Home {
    const fn new() -> Home {
        Home {
            namespace: Vec::new(),
            entry: false,
        }
    }

    fn of(prog: &php::PhpProgram) -> Home {
        Home {
            namespace: prog.namespace.clone(),
            entry: is_entry(prog),
        }
    }

    /// The packages it can be.
    fn packages(&self) -> BTreeSet<Vec<String>> {
        let main = self.entry.then(Vec::new);
        let each = main.iter().chain([&self.namespace]);
        each.filter_map(|ns| decls::lift_package(ns).ok()).collect()
    }

    fn may_share(&self, other: &Home) -> bool {
        self == other || !self.packages().is_disjoint(&other.packages())
    }

    fn surely_shares(&self, other: &Home) -> bool {
        let here = self.packages();
        here.len() == 1 && here == other.packages()
    }
}

#[derive(Clone, Default)]
pub(super) struct Answers {
    /// The functions of each file.
    functions: BTreeSet<(Home, Own)>,
    /// The methods of the classes and interfaces.
    methods: BTreeSet<String>,
    known: Known,
    /// The file being lifted, and its own functions.
    home: Home,
    own: BTreeSet<Own>,
    /// The functions that may be in its package, and what its `use`s bring in.
    here: BTreeSet<(Home, Own)>,
    used: Vec<Own>,
}

pub(super) fn is_entry(prog: &php::PhpProgram) -> bool {
    prog.items.iter().any(|item| match item {
        php::PhpItem::Stmt(_) => true,
        php::PhpItem::Function(f) => f.name == "main",
        _ => false,
    })
}

/// Whether a draft of `prog` is in `package Main`, where the one of each file with statements of its own is.
pub(super) fn becomes_main(prog: &php::PhpProgram) -> bool {
    let package = |ns: &[String]| decls::lift_package(ns).ok();
    is_entry(prog) || package(&prog.namespace) == package(&[])
}

/// Whether the draft of `prog` sees by its name alone what the draft of a file of a namespace declares.
pub(super) fn sees(prog: &php::PhpProgram) -> impl Fn(&[String]) -> bool + '_ {
    let package = |ns: &[String]| decls::lift_package(ns).ok();
    let (home, main) = (package(&prog.namespace), package(&[]));
    let entry = is_entry(prog);
    move |ns| {
        let there = package(ns);
        *ns == prog.namespace || there.is_some() && (there == home || entry && there == main)
    }
}

impl Answers {
    pub(super) const fn new() -> Answers {
        Answers {
            functions: BTreeSet::new(),
            methods: BTreeSet::new(),
            known: Known::new(),
            home: Home::new(),
            own: BTreeSet::new(),
            here: BTreeSet::new(),
            used: Vec::new(),
        }
    }

    /// The functions of the draft of `prog`.
    fn functions(prog: &php::PhpProgram) -> BTreeSet<Own> {
        let mut own: BTreeSet<Own> = BTreeSet::new();
        for item in &prog.items {
            match item {
                php::PhpItem::Function(f) => {
                    own.insert(Own::new(&f.name, &f.params, &prog.uses));
                }
                php::PhpItem::Enum(e) => {
                    let each = e.methods.iter();
                    own.extend(each.map(|m| Own::method(&prog.namespace, e, m, &prog.uses)));
                }
                php::PhpItem::Class(_) | php::PhpItem::Interface(_) | php::PhpItem::Stmt(_) => {}
            }
        }
        if is_entry(prog) {
            own.insert(Own::new("main", &[], &[]));
        }
        own
    }

    pub(super) fn add(&mut self, prog: &php::PhpProgram) {
        for item in &prog.items {
            match item {
                php::PhpItem::Enum(e) => self.known.add(&e.name),
                php::PhpItem::Class(c) => {
                    self.known.add(&c.name);
                    self.methods
                        .extend(c.members.iter().filter_map(|m| match m {
                            php::PhpMember::Method(m) => Some(m.name.clone()),
                            php::PhpMember::Prop { .. } | php::PhpMember::Const { .. } => None,
                        }));
                }
                php::PhpItem::Interface(i) => {
                    let named = i.methods.iter().map(|m| m.name.clone());
                    self.methods.extend(named);
                }
                php::PhpItem::Function(_) | php::PhpItem::Stmt(_) => {}
            }
        }
        let home = Home::of(prog);
        let own = Answers::functions(prog).into_iter();
        self.functions.extend(own.map(|f| (home.clone(), f)));
    }

    pub(super) fn extend(&mut self, other: Answers) {
        self.functions.extend(other.functions);
        self.methods.extend(other.methods);
        self.known.extend(other.known);
    }

    /// Before `prog` is lifted. `used`: the names a `use` brings in.
    pub(super) fn settle(&mut self, prog: &php::PhpProgram, used: &[String]) {
        self.home = Home::of(prog);
        self.own = Answers::functions(prog);
        let beside = self.functions.iter();
        let beside = beside.filter(|(home, _)| home.may_share(&self.home));
        self.here = beside.cloned().collect();
        self.used = used.iter().map(|name| Own::used(name)).collect();
    }

    /// Whether `f` of `home` is in the package of the file being lifted, whichever file becomes `package Main`.
    fn is_surely_here(&self, home: &Home, f: &Own) -> bool {
        (*home == self.home && self.own.contains(f)) || home.surely_shares(&self.home)
    }

    /// Whether `subject.name(rest)`, `given` arguments in all, may find something of the project.
    /// `no_object`: the subject is none.
    fn takes(&self, name: &str, given: usize, no_object: bool) -> bool {
        let fits = |f: &Own| f.name == name && (f.least..=f.most).contains(&given);
        let mut here = self.here.iter().map(|(_, f)| f).chain(&self.used);
        here.any(fits) || !no_object && self.methods.contains(name)
    }

    /// Refuse the method `m` of `e`, which becomes a function, beside one of the project that could take its calls,
    /// or whose calls it could take: phorj picks by the types.
    fn refuse_beside(
        &self,
        e: &php::PhpEnum,
        m: &php::PhpMethod,
        uses: &[php::PhpUse],
    ) -> Result<(), String> {
        let own = Own::method(&self.home.namespace, e, m, uses);
        let others = self.here.iter().map(|(_, f)| f);
        let mut others = others.filter(|f| f.of_enum != own.of_enum);
        if others.any(|f| f.meets(&own, &self.known)) {
            return Err(format!(
                "lift: line {}: the method `{name}` of the enum `{}` becomes a function `{name}` in the draft, beside another \
                 function `{name}` of the project, and a call of one could find the other. Rename one in the PHP and re-run.",
                m.line,
                e.name,
                name = m.name
            ));
        }
        Ok(())
    }

    /// Refuse a call of the method `name` of an enum whose function may land in another package, where a function this
    /// file may see could take it. `of`: the enum, where the call names it, by its full name in small letters.
    fn refuse_out_of_sight(&self, name: &str, of: Option<&str>) -> Result<(), String> {
        let there = self.functions.iter().filter(|(home, f)| {
            let meant = match (&f.of_enum, of) {
                (Some(e), Some(of)) => e.to_lowercase() == of,
                (Some(_), None) => f.on_a_value(),
                (None, _) => false,
            };
            meant && f.name == name && !self.is_surely_here(home, f)
        });
        for (home, f) in there {
            let here = self.here.iter().filter(|h| (&h.0, &h.1) != (home, f));
            // A function of another enum's values takes none of this one's.
            let mut here = here.filter(|(_, h)| !(f.on_a_value() && h.on_a_value()));
            if here.any(|(_, h)| h.meets(f, &self.known)) {
                return Err(format!(
                    "lift: the method `{name}` of the enum `{}` becomes a function of another package in the draft, \
                     and the call of it here would find the function `{name}` this file sees. Rename one in the PHP and \
                     re-run.",
                    f.of_enum.as_deref().unwrap_or_default()
                ));
            }
        }
        Ok(())
    }
}

/// See [`Answers::refuse_out_of_sight`].
pub(in crate::lift::lifter) fn refuse_out_of_sight(
    name: &str,
    of: Option<&str>,
) -> Result<(), String> {
    CURRENT.with(|c| c.borrow().answers.refuse_out_of_sight(name, of))
}

/// See [`Answers::refuse_beside`].
pub(in crate::lift::lifter) fn refuse_beside(
    e: &php::PhpEnum,
    m: &php::PhpMethod,
) -> Result<(), String> {
    CURRENT.with(|c| {
        let c = c.borrow();
        c.answers.refuse_beside(e, m, &c.uses)
    })
}

/// A call of phorj's own `module` on `subject`: `subject.name(rest)`, or `Module.name(subject, rest)` where something
/// of the project may answer the first form. Written only after every operand lifted, so a failed lift leaves no
/// import behind.
pub(in crate::lift::lifter) fn core_call(
    module: &'static str,
    subject: Expr,
    name: &str,
    mut rest: Vec<Expr>,
) -> Expr {
    // PHP has one function for a list and a map, phorj one for each. Its subject is an array, so no object.
    let of_both = ["Core.List", "Core.Map"];
    let of_both = of_both.contains(&module)
        && of_both
            .iter()
            .all(|m| crate::native::index_of(m, name).is_some());
    let seen = match &subject {
        Expr::Ident(var, _) if super::super::shapes::is_map_var(var) => Some("Core.Map"),
        Expr::Ident(var, _) if super::super::shapes::coll_leaf(var).is_some() => Some("Core.List"),
        Expr::List(..) => Some("Core.List"),
        Expr::Map(..) => Some("Core.Map"),
        _ => None,
    };
    let module = seen.filter(|_| of_both).unwrap_or(module);
    record_native_module(module);
    let given = rest.len() + 1;
    if !CURRENT.with(|c| c.borrow().answers.takes(name, given, of_both)) {
        return super::super::arity_fns::member_call(subject, name, rest);
    }
    let leaf = module.rsplit('.').next().unwrap_or(module);
    rest.insert(0, subject);
    super::super::arity_fns::member_call(Expr::Ident(leaf.to_string(), SP), name, rest)
}
