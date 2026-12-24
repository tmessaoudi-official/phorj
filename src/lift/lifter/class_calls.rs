//! `parent::m()`, `A::m()` and `self::m()`. PHP writes a call of an ancestor's method, of a static method and of a
//! method of this object alike; phorj has a form for each: `parent.m()`, `A::m()` and `this.m()`.

use super::*;
use std::collections::BTreeMap;

/// The classes of the draft, by leaf name in small letters.
#[derive(Clone, Default)]
pub(super) struct Kin {
    classes: BTreeMap<String, Class>,
    /// Each class's place in a walk of the family trees, and the end of what stands below it.
    places: BTreeMap<String, (usize, usize)>,
    /// The places of the classes that write a method of this name, in order.
    writers: BTreeMap<String, Vec<usize>>,
}

#[derive(Clone)]
struct Class {
    parent: Option<String>,
    is_final: bool,
    methods: BTreeMap<String, Method>,
}

#[derive(Clone, Copy)]
struct Method {
    is_static: bool,
    /// No class below may write its own.
    sealed: bool,
}

fn key(name: &str) -> String {
    let leaf = name.rsplit('\\').next().unwrap_or(name);
    leaf.to_lowercase()
}

impl Kin {
    pub(super) const fn new() -> Kin {
        Kin {
            classes: BTreeMap::new(),
            places: BTreeMap::new(),
            writers: BTreeMap::new(),
        }
    }

    pub(super) fn add(&mut self, c: &php::PhpClass) {
        let mut class = Class {
            parent: c.extends.clone(),
            is_final: c.is_final,
            methods: BTreeMap::new(),
        };
        for m in &c.members {
            if let php::PhpMember::Method(m) = m {
                let how = Method {
                    is_static: m.is_static,
                    sealed: m.is_final || m.vis == php::PhpVisibility::Private,
                };
                class.methods.insert(m.name.to_lowercase(), how);
            }
        }
        self.classes.insert(key(&c.name), class);
    }

    pub(super) fn extend(&mut self, other: Kin) {
        self.classes.extend(other.classes);
    }

    /// Once every class is known.
    pub(super) fn settle(&mut self) {
        self.places.clear();
        self.writers.clear();
        let mut below: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for (name, c) in &self.classes {
            let parent = c.parent.as_deref().map(key);
            let root = parent.filter(|p| self.classes.contains_key(p));
            below
                .entry(root.unwrap_or_default())
                .or_default()
                .push(name);
        }
        let mut open: Vec<(&String, bool)> = Vec::new();
        open.extend(below.get("").into_iter().flatten().map(|c| (*c, false)));
        let mut at = 0;
        while let Some((name, left)) = open.pop() {
            if left {
                self.places.entry(name.clone()).and_modify(|p| p.1 = at);
                continue;
            }
            self.places.insert(name.clone(), (at, at));
            for method in self.classes[name].methods.keys() {
                self.writers.entry(method.clone()).or_default().push(at);
            }
            at += 1;
            open.push((name, true));
            open.extend(below.get(name).into_iter().flatten().map(|c| (*c, false)));
        }
    }

    /// `class` and its ancestors as written, nearest first; it ends at one no file declares.
    fn line(&self, class: &str) -> Vec<String> {
        let mut line = vec![class.to_string()];
        // No longer than the classes there are, however the clauses run in a ring.
        while line.len() <= self.classes.len() {
            let above = self.classes.get(&key(&line[line.len() - 1]));
            let Some(parent) = above.and_then(|c| c.parent.clone()) else {
                break;
            };
            line.push(parent);
        }
        line
    }

    fn method(&self, line: &[String], name: &str) -> Option<(usize, Method)> {
        let name = name.to_lowercase();
        line.iter().enumerate().find_map(|(i, c)| {
            let class = self.classes.get(&key(c))?;
            class.methods.get(&name).map(|m| (i, *m))
        })
    }

    /// Whether a class below `class` writes its own `name`.
    fn written_below(&self, class: &str, name: &str) -> bool {
        let Some((at, end)) = self.places.get(&key(class)) else {
            return false;
        };
        let writers = self.writers.get(&name.to_lowercase());
        writers.is_some_and(|w| {
            w.get(w.partition_point(|p| p <= at))
                .is_some_and(|p| p < end)
        })
    }
}

fn dotted(object: Expr, name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        callee: Box::new(Expr::Member {
            object: Box::new(object),
            name: name.to_string(),
            safe: false,
            sep: crate::ast::MemberSep::Dot,
            span: SP,
        }),
        args,
        type_args: Vec::new(),
        span: SP,
    }
}

/// The call `class::name(args)` when it is no call of a static method.
pub(super) fn on_this_object(
    class: &str,
    name: &str,
    args: &[php::PhpExpr],
) -> Result<Option<Expr>, String> {
    let own = current_class();
    if own.is_empty() {
        return Ok(None);
    }
    super::project_names::with_kin(|kin| {
        let line = kin.line(&own);
        let named_parent = class.eq_ignore_ascii_case("parent");
        let at = if named_parent {
            Some(1)
        } else {
            line.iter().position(|c| key(c) == key(class))
        };
        let Some(at) = at else { return Ok(None) };
        let above = line.get(at..).unwrap_or(&[]);
        let found = kin.method(above, name);
        if found.is_some_and(|(_, m)| m.is_static) {
            return Ok(None);
        }
        let constructs = name.eq_ignore_ascii_case("__construct");
        if at > 0 {
            // A method no file declares may be static: a call by the name of its class stays as it is.
            if found.is_none() && !named_parent && !constructs {
                return Ok(None);
            }
            let mut args = lift_exprs(args)?;
            // PHP's own exceptions take no message as an empty one.
            let builtin = above
                .last()
                .is_some_and(|c| exceptions_cover::is_builtin(c));
            if constructs && found.is_none() && builtin {
                if args.len() > 1 {
                    return Err(format!(
                        "lift: a phorj error holds its message alone; the constructor of `{own}` also passes a code or \
                         an earlier exception to `{class}::__construct()`"
                    ));
                }
                if args.is_empty() {
                    args.push(Expr::Str(Vec::new(), SP));
                }
            }
            return Ok(Some(Expr::ParentCall {
                ancestor: (!named_parent)
                    .then(|| line[at].rsplit('\\').next().unwrap_or(class).to_string()),
                method: if constructs { "constructor" } else { name }.to_string(),
                args,
                span: SP,
            }));
        }
        let Some((declared_at, method)) = found else {
            return Ok(None);
        };
        let one = (declared_at == 0 && method.sealed)
            || kin.classes.get(&key(&own)).is_some_and(|c| c.is_final)
            || !kin.written_below(&own, name);
        if !one {
            return Err(format!(
                "lift: `{own}::{name}()` runs the method of `{own}` whatever class the object is of, and a class \
                 below has its own; phorj calls that one — make this one private, or move its body into a private \
                 method both call"
            ));
        }
        Ok(Some(dotted(Expr::This(SP), name, lift_exprs(args)?)))
    })
}

/// The class `parent::NAME` reads its constant or static property from: the parent, which has those of its own
/// ancestors too.
pub(super) fn holder(class: &str) -> String {
    if !class.eq_ignore_ascii_case("parent") {
        return class.to_string();
    }
    super::project_names::with_kin(|kin| {
        let line = kin.line(&current_class());
        let parent = line.get(1).map_or(class, String::as_str);
        parent.rsplit('\\').next().unwrap_or(parent).to_string()
    })
}
