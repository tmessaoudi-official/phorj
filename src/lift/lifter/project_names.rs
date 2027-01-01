//! What the files of a project declare, by name: the calls whose result must be used, the functions and the
//! classes. A directory lift gathers every file before it lifts one; a single file sees its own.

use super::class_calls::Kin;
use super::*;
use std::collections::BTreeSet;

mod answers;
mod meanings;
mod own;
pub(super) use answers::{core_call, refuse_beside, refuse_out_of_sight};
#[cfg(test)]
pub(in crate::lift) use meanings::draft_takes;
pub(super) use meanings::{
    one_name_for_two, refuse_enum_method, refuse_named_like_an_import, refuse_two_meanings,
};

#[derive(Clone, Default)]
pub(in crate::lift) struct Names {
    /// The functions, and the methods as `.name`, declared to return something somewhere.
    returning: BTreeSet<String>,
    /// The classes, with the namespace they are in.
    classes: BTreeSet<(Vec<String>, String)>,
    /// The classes, interfaces and enums, with their namespace.
    types: BTreeSet<(Vec<String>, String)>,
    /// The functions of the draft, those an enum's methods become included, with their namespace.
    functions: BTreeSet<(Vec<String>, String)>,
    /// The functions PHP declares, with their namespace.
    php_functions: BTreeSet<(Vec<String>, String)>,
    /// The functions only the draft has in a file with statements of its own, which becomes `package Main`.
    of_entry: BTreeSet<String>,
    /// Those PHP has there too.
    php_of_entry: BTreeSet<String>,
    /// What can be called with a named argument.
    callables: BTreeSet<Callable>,
    kin: Kin,
    answers: answers::Answers,
    /// The functions the file being lifted sees by their name alone that an enum's methods become, and those PHP sees
    /// there.
    lowered: BTreeSet<String>,
    declared: BTreeSet<String>,
    /// The `use`s of that file.
    uses: Vec<php::PhpUse>,
}

/// A function, a method or a constructor, and the names of its parameters.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Callable {
    /// In small letters: `name` for a function, `.name` for a method, `Class.__construct` for a constructor.
    key: String,
    namespace: Vec<String>,
    /// Inside the method of an enum, the name of the value it is called on.
    receiver: Option<String>,
    /// Each parameter, and whether it is a promoted one.
    params: Vec<(String, bool)>,
}

impl Callable {
    fn new(prog: &php::PhpProgram, key: String, params: &[php::PhpParam]) -> Callable {
        let named = params
            .iter()
            .map(|p| (p.name.clone(), p.promotion.is_some()));
        Callable {
            key: key.to_lowercase(),
            namespace: prog.namespace.clone(),
            receiver: None,
            params: named.collect(),
        }
    }

    fn method(prog: &php::PhpProgram, class: &str, m: &php::PhpMethod) -> Callable {
        let of = if m.name.eq_ignore_ascii_case("__construct") {
            class
        } else {
            ""
        };
        Callable::new(prog, format!("{of}.{}", m.name), &m.params)
    }
}

/// What a named argument becomes in the draft.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Named {
    /// Its parameter keeps its name.
    Kept,
    /// Its parameter is renamed.
    Renamed,
    /// What is called is not known: the word alone decides.
    Unknown,
    /// Several declarations have the name that is called, and only some rename the parameter.
    Either,
}

thread_local! {
    static PROJECT: std::cell::RefCell<Names> = const { std::cell::RefCell::new(Names {
        returning: BTreeSet::new(),
        classes: BTreeSet::new(),
        types: BTreeSet::new(),
        functions: BTreeSet::new(),
        php_functions: BTreeSet::new(),
        of_entry: BTreeSet::new(),
        php_of_entry: BTreeSet::new(),
        callables: BTreeSet::new(),
        kin: Kin::new(),
        answers: answers::Answers::new(),
        lowered: BTreeSet::new(),
        declared: BTreeSet::new(),
        uses: Vec::new(),
    }) };
    static CURRENT: std::cell::RefCell<Names> = const { std::cell::RefCell::new(Names {
        returning: BTreeSet::new(),
        classes: BTreeSet::new(),
        types: BTreeSet::new(),
        functions: BTreeSet::new(),
        php_functions: BTreeSet::new(),
        of_entry: BTreeSet::new(),
        php_of_entry: BTreeSet::new(),
        callables: BTreeSet::new(),
        kin: Kin::new(),
        answers: answers::Answers::new(),
        lowered: BTreeSet::new(),
        declared: BTreeSet::new(),
        uses: Vec::new(),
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
        out.answers.add(prog);
        let mut methods: Vec<&php::PhpMethod> = Vec::new();
        for item in &prog.items {
            if !matches!(item, php::PhpItem::Function(_)) {
                let named = php::php_item_name(item).map(str::to_string);
                out.types.extend(named.map(|n| (prog.namespace.clone(), n)));
            }
            match item {
                php::PhpItem::Function(f) => {
                    if returns(&f.ret) {
                        out.returning.insert(f.name.clone());
                    }
                    let named = (prog.namespace.clone(), f.name.clone());
                    out.php_functions.insert(named.clone());
                    out.functions.insert(named);
                    out.callables
                        .insert(Callable::new(prog, f.name.clone(), &f.params));
                }
                php::PhpItem::Class(c) => {
                    out.classes.insert((prog.namespace.clone(), c.name.clone()));
                    out.kin.add(prog, c);
                    let own = c.members.iter().filter_map(|m| match m {
                        php::PhpMember::Method(m) => Some(m),
                        php::PhpMember::Prop { .. } | php::PhpMember::Const { .. } => None,
                    });
                    out.callables
                        .extend(own.clone().map(|m| Callable::method(prog, &c.name, m)));
                    methods.extend(own);
                }
                php::PhpItem::Enum(e) => {
                    let lowered = e.methods.iter();
                    out.functions
                        .extend(lowered.map(|m| (prog.namespace.clone(), m.name.clone())));
                    methods.extend(&e.methods);
                    let receiver = Some(enums::receiver_name(&e.name));
                    out.callables.extend(e.methods.iter().map(|m| Callable {
                        receiver: receiver.clone(),
                        ..Callable::method(prog, &e.name, m)
                    }));
                }
                php::PhpItem::Interface(i) => {
                    methods.extend(&i.methods);
                    let named = i.methods.iter();
                    out.callables
                        .extend(named.map(|m| Callable::method(prog, &i.name, m)));
                }
                // The draft's own `main` holds the statements of the file.
                php::PhpItem::Stmt(_) => {
                    out.functions
                        .insert((prog.namespace.clone(), "main".to_string()));
                }
            }
        }
        if answers::is_entry(prog) {
            let lowered = out.functions.difference(&out.php_functions);
            out.of_entry.extend(lowered.map(|(_, name)| name.clone()));
            let own = out.php_functions.iter().map(|(_, name)| name.clone());
            out.php_of_entry.extend(own);
        }
        let named = methods.iter().filter(|m| returns(&m.ret));
        out.returning.extend(named.map(|m| format!(".{}", m.name)));
        out
    }

    /// Every file of the project was read into these.
    pub(in crate::lift) fn is_whole(&mut self) {
        self.kin.is_whole();
    }

    pub(in crate::lift) fn extend(&mut self, other: Names) {
        self.returning.extend(other.returning);
        self.classes.extend(other.classes);
        self.types.extend(other.types);
        self.functions.extend(other.functions);
        self.php_functions.extend(other.php_functions);
        self.of_entry.extend(other.of_entry);
        self.php_of_entry.extend(other.php_of_entry);
        self.callables.extend(other.callables);
        self.kin.extend(other.kin);
        self.answers.extend(other.answers);
    }
}

/// What the files around the next ones declare; `Names::default()` for none.
pub(in crate::lift) fn set_project_names(names: Names) {
    PROJECT.with(|p| *p.borrow_mut() = names);
}

pub(super) fn begin_file(prog: &php::PhpProgram) {
    let mut all = PROJECT.with(|p| p.borrow().clone());
    all.extend(Names::of(prog));
    all.kin.settle(prog);
    let (sees, main) = (answers::sees(prog), answers::becomes_main(prog));
    let here = |set: &BTreeSet<(Vec<String>, String)>| -> BTreeSet<String> {
        let own = set.iter().filter(|(ns, _)| sees(ns));
        own.map(|(_, name)| name.clone()).collect()
    };
    all.declared = here(&all.php_functions);
    all.lowered = here(&(&all.functions - &all.php_functions));
    if main {
        all.lowered.extend(all.of_entry.iter().cloned());
    } else {
        all.php_of_entry.clear();
    }
    all.uses.clone_from(&prog.uses);
    let used = prog.uses.iter().filter(|u| u.written);
    let used: Vec<String> = used
        .filter_map(|u| u.alias.as_ref().or(u.path.last()).cloned())
        .collect();
    all.answers.settle(prog, &used);
    CURRENT.with(|c| *c.borrow_mut() = all);
}

pub(super) fn with_kin<T>(ask: impl FnOnce(&Kin) -> T) -> T {
    CURRENT.with(|c| ask(&c.borrow().kin))
}

pub(super) fn is_class(namespace: &[String], name: &str) -> bool {
    CURRENT.with(|c| {
        let key = (namespace.to_vec(), name.to_string());
        c.borrow().classes.contains(&key)
    })
}

/// Whether a draft of `package` has a type `name` beside it.
pub(super) fn is_type_of(package: &[String], name: &str) -> bool {
    CURRENT.with(|c| {
        let c = c.borrow();
        let mut named = c.types.iter().filter(|(_, n)| n == name);
        named.any(|(ns, _)| decls::lift_package(ns).is_ok_and(|p| p == package))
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

/// What the argument `name:` becomes in a call of `key` (see [`Callable`]), whose parameter `rename` renames by
/// the names taken where it is declared.
pub(super) fn named_argument(key: &str, name: &str) -> Named {
    let key = key.to_lowercase();
    CURRENT.with(|c| {
        let c = c.borrow();
        let answers = |pick: &dyn Fn(&str) -> bool| -> BTreeSet<bool> {
            let called = c.callables.iter().filter(|f| pick(&f.key));
            called
                .filter_map(|f| {
                    let (_, promoted) = f.params.iter().find(|(p, _)| p == name)?;
                    let function = (f.namespace.clone(), name.to_string());
                    Some(
                        c.functions.contains(&function)
                            || f.receiver.as_deref() == Some(name)
                            || (crate::tokenizer::is_reserved_word(name) && !promoted),
                    )
                })
                .collect()
        };
        let mut found = answers(&|k| k == key);
        // A constructor a class inherits, or one called through `parent`.
        if found.is_empty() && key.ends_with(".__construct") {
            found = answers(&|k| k.ends_with(".__construct"));
        }
        match (found.contains(&true), found.contains(&false)) {
            (true, true) => Named::Either,
            (true, false) => Named::Renamed,
            (false, true) => Named::Kept,
            (false, false) => Named::Unknown,
        }
    })
}

/// A call written for what it does, whose result phorj wants used or named as dropped (`E-UNUSED-VALUE`).
/// `discard` is legal on a `void` call too, so a name one class returns something from is enough.
pub(super) fn drops_a_result(e: &php::PhpExpr) -> bool {
    let name = match e {
        php::PhpExpr::New { .. } => return true,
        php::PhpExpr::Call { callee, .. } => match &**callee {
            php::PhpExpr::Name(n) => n.clone(),
            // What a closure returns is not looked for.
            _ => return true,
        },
        php::PhpExpr::Binary {
            op: php::PhpBinOp::And | php::PhpBinOp::Or,
            ..
        } => return true,
        php::PhpExpr::Match { arms, .. } => return arms.iter().any(|a| drops_a_result(&a.body)),
        php::PhpExpr::MethodCall { name, .. } | php::PhpExpr::StaticCall { name, .. } => {
            format!(".{name}")
        }
        _ => return false,
    };
    CURRENT.with(|c| c.borrow().returning.contains(&name))
}
