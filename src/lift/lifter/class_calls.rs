//! `parent::m()`, `A::m()` and `self::m()`. PHP writes a call of an ancestor's method, of a static method and of a
//! method of this object alike; phorj has a form for each: `parent.m()`, `A::m()` and `this.m()`.

use super::*;
use std::collections::BTreeMap;

/// The classes of the draft, by full name in small letters (`app\\base`).
#[derive(Clone, Default)]
pub(super) struct Kin {
    /// Where the names of the file being lifted are read.
    here: Place,
    /// Whether every file of the project was read into this.
    whole: bool,
    classes: BTreeMap<String, Class>,
    /// Each class's place in a walk of the family trees, and the end of what stands below it.
    places: BTreeMap<String, (usize, usize)>,
    /// The places of the classes that write a method of this name, in order.
    writers: BTreeMap<String, Vec<usize>>,
}

/// What the names of classes in a file mean: its namespace, and what its `use`s name, by the name they give.
#[derive(Clone, Default)]
struct Place {
    namespace: Vec<String>,
    /// The name in small letters, the name as written, and the class.
    uses: Vec<(String, String, Vec<String>)>,
}

impl Place {
    const fn new() -> Place {
        Place {
            namespace: Vec::new(),
            uses: Vec::new(),
        }
    }

    fn of(prog: &php::PhpProgram) -> Place {
        let named = prog.uses.iter().filter_map(|u| {
            let name = u.alias.as_ref().or(u.path.last())?;
            Some((name.to_lowercase(), name.clone(), u.path.clone()))
        });
        // `\S`: a class without a namespace, which needs no `use`.
        let of_root = prog.names.iter().filter_map(|n| match &n.segs[..] {
            [name] if n.rooted && n.kind == php::PhpNameKind::Class => {
                Some((name.to_lowercase(), name.clone(), n.segs.clone()))
            }
            _ => None,
        });
        Place {
            namespace: prog.namespace.clone(),
            uses: named.chain(of_root).collect(),
        }
    }

    fn used(&self, name: &str) -> Option<&(String, String, Vec<String>)> {
        let name = name.to_lowercase();
        self.uses.iter().find(|(n, _, _)| *n == name)
    }

    /// The key of the class `name` means here.
    fn key(&self, name: &str) -> String {
        match self.used(name) {
            Some((_, _, path)) => path.join("\\").to_lowercase(),
            None => full_name(&self.namespace, name).to_lowercase(),
        }
    }
}

/// The class `name` of `namespace`: `App\Base`.
pub(super) fn full_name(namespace: &[String], name: &str) -> String {
    let mut path = namespace.to_vec();
    path.push(name.to_string());
    path.join("\\")
}

#[derive(Clone)]
struct Class {
    name: String,
    /// Its parent's key, and that name as written.
    parent: Option<(String, String)>,
    is_final: bool,
    methods: BTreeMap<String, Method>,
}

#[derive(Clone)]
struct Method {
    name: String,
    is_static: bool,
    is_private: bool,
    is_final: bool,
}

impl Kin {
    pub(super) const fn new() -> Kin {
        Kin {
            here: Place::new(),
            whole: false,
            classes: BTreeMap::new(),
            places: BTreeMap::new(),
            writers: BTreeMap::new(),
        }
    }

    pub(super) fn add(&mut self, prog: &php::PhpProgram, c: &php::PhpClass) {
        let place = Place::of(prog);
        let mut class = Class {
            name: c.name.clone(),
            parent: c.extends.as_ref().map(|p| (place.key(p), p.clone())),
            is_final: c.is_final,
            methods: BTreeMap::new(),
        };
        for m in &c.members {
            if let php::PhpMember::Method(m) = m {
                let how = Method {
                    name: spelled_method(&m.name).to_string(),
                    is_static: m.is_static,
                    is_private: m.vis == php::PhpVisibility::Private,
                    is_final: m.is_final,
                };
                class.methods.insert(m.name.to_lowercase(), how);
            }
        }
        let key = full_name(&prog.namespace, &c.name).to_lowercase();
        self.classes.insert(key, class);
    }

    pub(super) fn extend(&mut self, other: Kin) {
        self.classes.extend(other.classes);
    }

    /// Every file of the project was read into this.
    pub(super) fn is_whole(&mut self) {
        self.whole = true;
    }

    /// Once every class is known, for the names in the file `prog`.
    pub(super) fn settle(&mut self, prog: &php::PhpProgram) {
        self.here = Place::of(prog);
        self.places.clear();
        self.writers.clear();
        let mut below: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for (name, c) in &self.classes {
            let parent = c.parent.as_ref().map(|(key, _)| key.clone());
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

    /// The key of the class being lifted, and those of its ancestors, nearest first, each with its name as
    /// written; it ends at one no file declares.
    fn line(&self, class: &str) -> Vec<(String, String)> {
        let own = full_name(&self.here.namespace, class).to_lowercase();
        let mut line = vec![(own, class.to_string())];
        // No longer than the classes there are, however the clauses run in a ring.
        while line.len() <= self.classes.len() {
            let above = self.classes.get(&line[line.len() - 1].0);
            let Some(parent) = above.and_then(|c| c.parent.clone()) else {
                break;
            };
            line.push(parent);
        }
        line
    }

    /// The full name, in small letters, of what `name` means in the file being lifted.
    pub(super) fn key(&self, name: &str) -> String {
        self.here.key(name)
    }

    fn method(&self, line: &[(String, String)], name: &str) -> Option<(usize, &Method)> {
        let name = name.to_lowercase();
        line.iter().enumerate().find_map(|(i, (key, _))| {
            let class = self.classes.get(key)?;
            class.methods.get(&name).map(|m| (i, m))
        })
    }

    /// The class `written` names here, as phorj must write it: the name its `use` gives, or its own.
    fn spelled(&self, written: &str) -> String {
        if let Some((_, name, _)) = self.here.used(written) {
            return name.clone();
        }
        let class = self.classes.get(&self.here.key(written));
        class.map_or(written, |c| c.name.as_str()).to_string()
    }

    /// Whether a class below the one of this key writes its own `name`.
    fn written_below(&self, class: &str, name: &str) -> bool {
        let Some((at, end)) = self.places.get(class) else {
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

/// A method as the draft names it: PHP's `__toString` is phorj's `#[ToString] toString`.
pub(super) fn spelled_method(name: &str) -> &str {
    match name {
        "__toString" => "toString",
        _ => name,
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
            let named = kin.here.key(class);
            line.iter().position(|(key, _)| *key == named)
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
                .is_some_and(|(_, c)| exceptions_cover::is_builtin(c));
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
                ancestor: (!named_parent).then(|| kin.spelled(class)),
                method: match found {
                    _ if constructs => "constructor",
                    Some((_, m)) => &m.name,
                    None => spelled_method(name),
                }
                .to_string(),
                args,
                span: SP,
            }));
        }
        let Some((declared_at, method)) = found else {
            return Ok(None);
        };
        // No class below has another that `this.m()` would run.
        let one = method.is_final
            || (method.is_private && declared_at == 0)
            || kin.classes.get(&line[0].0).is_some_and(|c| c.is_final);
        let below = !one && kin.written_below(&line[0].0, name);
        if !one && !kin.whole {
            exceptions_cover::note(format!(
                "// verify: `self::{0}()` runs the method of `{1}`. A class below with a `{0}` of its own, in a \
                 file this lift did not read, has that one called here.\n",
                method.name, line[declared_at].1
            ));
        }
        if below {
            return Err(format!(
                "lift: `{own}::{name}()` runs the method of `{}` whatever class the object is of, and a class \
                 below has its own; phorj calls that one — make this one private, or move its body into a private \
                 method both call",
                line[declared_at].1
            ));
        }
        let name = method.name.clone();
        Ok(Some(dotted(Expr::This(SP), &name, lift_exprs(args)?)))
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
        line.get(1)
            .map_or(class, |(_, written)| written.as_str())
            .to_string()
    })
}
