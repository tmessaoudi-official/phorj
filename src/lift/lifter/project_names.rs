//! What the files of a project declare, by name: the calls whose result must be used, the functions and the
//! classes. A directory lift gathers every file before it lifts one; a single file sees its own.

use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Default)]
pub(in crate::lift) struct Names {
    /// The functions, and the methods as `.name`, declared to return something somewhere.
    returning: BTreeSet<String>,
    /// The classes, with the namespace they are in.
    classes: BTreeSet<(Vec<String>, String)>,
    /// The functions of the draft, those an enum's methods become included, with their namespace.
    functions: BTreeSet<(Vec<String>, String)>,
}

thread_local! {
    static PROJECT: std::cell::RefCell<Names> = const { std::cell::RefCell::new(Names {
        returning: BTreeSet::new(),
        classes: BTreeSet::new(),
        functions: BTreeSet::new(),
    }) };
    static CURRENT: std::cell::RefCell<Names> = const { std::cell::RefCell::new(Names {
        returning: BTreeSet::new(),
        classes: BTreeSet::new(),
        functions: BTreeSet::new(),
    }) };
}

impl Names {
    pub(in crate::lift) fn of(prog: &php::PhpProgram) -> Names {
        let mut out = Names::default();
        let returns = |ret: &Option<php::PhpType>| match ret {
            Some(php::PhpType::Named(n)) => n != "void" && n != "never",
            Some(_) => true,
            None => false,
        };
        let mut methods: Vec<&php::PhpMethod> = Vec::new();
        for item in &prog.items {
            match item {
                php::PhpItem::Function(f) => {
                    if returns(&f.ret) {
                        out.returning.insert(f.name.clone());
                    }
                    out.functions
                        .insert((prog.namespace.clone(), f.name.clone()));
                }
                php::PhpItem::Class(c) => {
                    out.classes.insert((prog.namespace.clone(), c.name.clone()));
                    methods.extend(c.members.iter().filter_map(|m| match m {
                        php::PhpMember::Method(m) => Some(m),
                        php::PhpMember::Prop { .. } | php::PhpMember::Const { .. } => None,
                    }));
                }
                php::PhpItem::Enum(e) => {
                    let lowered = e.methods.iter();
                    out.functions
                        .extend(lowered.map(|m| (prog.namespace.clone(), m.name.clone())));
                    methods.extend(&e.methods);
                }
                php::PhpItem::Interface(i) => methods.extend(&i.methods),
                php::PhpItem::Stmt(_) => {}
            }
        }
        let named = methods.iter().filter(|m| returns(&m.ret));
        out.returning.extend(named.map(|m| format!(".{}", m.name)));
        out
    }

    pub(in crate::lift) fn extend(&mut self, other: Names) {
        self.returning.extend(other.returning);
        self.classes.extend(other.classes);
        self.functions.extend(other.functions);
    }
}

/// What the files around the next ones declare; `Names::default()` for none.
pub(in crate::lift) fn set_project_names(names: Names) {
    PROJECT.with(|p| *p.borrow_mut() = names);
}

pub(super) fn begin_file(prog: &php::PhpProgram) {
    let mut all = PROJECT.with(|p| p.borrow().clone());
    all.extend(Names::of(prog));
    CURRENT.with(|c| *c.borrow_mut() = all);
}

pub(super) fn is_class(namespace: &[String], name: &str) -> bool {
    CURRENT.with(|c| {
        let key = (namespace.to_vec(), name.to_string());
        c.borrow().classes.contains(&key)
    })
}

/// The names of the functions `namespace` declares.
pub(super) fn functions_of(namespace: &[String]) -> BTreeSet<String> {
    CURRENT.with(|c| {
        let c = c.borrow();
        let own = c.functions.iter().filter(|(ns, _)| ns == namespace);
        own.map(|(_, name)| name.clone()).collect()
    })
}

/// A call written for what it does, whose result phorj wants used or named as dropped (`E-UNUSED-VALUE`).
/// `discard` is legal on a `void` call too, so a name one class returns something from is enough.
pub(super) fn drops_a_result(e: &php::PhpExpr) -> bool {
    let name = match e {
        php::PhpExpr::New { .. } => return true,
        php::PhpExpr::Call { callee, .. } => match &**callee {
            php::PhpExpr::Name(n) => n.clone(),
            _ => return false,
        },
        php::PhpExpr::MethodCall { name, .. } | php::PhpExpr::StaticCall { name, .. } => {
            format!(".{name}")
        }
        _ => return false,
    };
    CURRENT.with(|c| c.borrow().returning.contains(&name))
}
