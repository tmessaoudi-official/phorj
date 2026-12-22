//! PHP transpiler — a method parameter that must be `mixed` because a supertype's is.
//!
//! A type parameter has no PHP hint but `mixed`: `interface Comp<T> { function cmp(T o): int; }` takes
//! `mixed $o`. PHP lets a class widen what a method takes and never narrow it, so `V implements
//! Comp<int>` cannot say `int $o`: PHP refuses to load the file. The method, and every one that
//! overrides it, takes `mixed` as well. The checker has proved the arguments.
//!
//! Every other type of a method's signature is the one PHP can check where it declares the class
//! (`variance.rs`).

use super::*;
use crate::ast::{Item, Param};
use std::collections::{BTreeMap, BTreeSet};

/// The parameter positions of a method that are written `mixed` though their type has a hint, by the
/// method's place in the source and its name.
pub(super) type WideParams = HashMap<(usize, String), BTreeSet<usize>>;

pub(super) fn key(f: &FunctionDecl) -> (usize, String) {
    (f.span.start, f.name.clone())
}

impl Transpiler {
    /// The PHP hint of parameter `i`, which is `p`, of the method `f` of type `owner`.
    fn method_param_type(
        &self,
        owner: Option<&str>,
        f: &FunctionDecl,
        i: usize,
        p: &Param,
    ) -> String {
        let wide = self.wide_params.get(&key(f));
        if wide.is_some_and(|w| w.contains(&i)) {
            "mixed".into()
        } else {
            self.emit_type(&self.php_method_param(owner, &f.name, i, &p.ty))
        }
    }

    /// `f`'s parameter list in PHP, `f` being a method of type `owner`; none for a free function or a
    /// member of an overload set, which no method overrides.
    pub(super) fn method_params(&self, owner: Option<&str>, f: &FunctionDecl) -> Vec<String> {
        let one = |(i, p): (usize, &Param)| {
            format!("{} ${}", self.method_param_type(owner, f, i, p), p.name)
        };
        f.params.iter().enumerate().map(one).collect()
    }

    /// `f`'s return type in PHP, with its `: `.
    pub(super) fn method_ret(&self, owner: Option<&str>, f: &FunctionDecl) -> String {
        self.ret_suffix(&self.php_method_ret(owner, &f.name, &f.ret))
    }

    /// Work out [`WideParams`] for the program: every method a type runs is held to the methods of its
    /// supertypes, and again while one more position was widened, so an override of a widened method
    /// follows it.
    pub(super) fn seed_wide_params(&mut self, program: &Program) {
        let types = types_of(program);
        let origins = self.method_origins(program);
        let takes_mixed =
            |f: &&&FunctionDecl| f.params.iter().any(|p| self.emit_type(&p.ty) == "mixed");
        let names: BTreeSet<&str> = types
            .values()
            .flat_map(|t| t.methods.values().flatten())
            .filter(takes_mixed)
            .map(|f| f.name.as_str())
            .collect();
        // What `name` runs on type `ty`: its own declaration, or the one it inherits. An overload set
        // takes any arguments (its dispatcher), so it is held to nothing.
        let runs = |ty: &str, name: &str| -> Option<&FunctionDecl> {
            let (owner, own_name) = match origins.get(&(ty.to_string(), name.to_string())) {
                Some((o, n)) => (o.as_str(), n.as_str()),
                None => (ty, name),
            };
            match types.get(owner)?.methods.get(own_name)?.as_slice() {
                [one] => Some(one),
                _ => None,
            }
        };
        let mut wide = WideParams::new();
        let mut again = !names.is_empty();
        while again {
            again = false;
            for ty in types.keys() {
                for above in supertypes(ty, &types) {
                    for name in &names {
                        let (Some(f), Some(up)) = (runs(ty, name), runs(above, name)) else {
                            continue;
                        };
                        if key(f) == key(up) {
                            continue;
                        }
                        for (i, (p, q)) in f.params.iter().zip(&up.params).enumerate() {
                            let up_wide = wide.get(&key(up)).is_some_and(|w| w.contains(&i))
                                || self.emit_type(&q.ty) == "mixed";
                            if up_wide && self.emit_type(&p.ty) != "mixed" {
                                again |= wide.entry(key(f)).or_default().insert(i);
                            }
                        }
                    }
                }
            }
        }
        self.wide_params = wide;
    }
}

/// A class, interface or trait: the types named above it, and its own methods by name.
#[derive(Default)]
pub(super) struct TypeRow<'p> {
    above: Vec<&'p str>,
    pub(super) methods: BTreeMap<&'p str, Vec<&'p FunctionDecl>>,
}

pub(super) fn types_of(program: &Program) -> BTreeMap<&str, TypeRow<'_>> {
    let mut out = BTreeMap::new();
    for item in &program.items {
        let (name, above, methods): (&str, Vec<&str>, Vec<&FunctionDecl>) = match item {
            Item::Class(c) => {
                let above = c.extends.iter().chain(&c.implements).map(String::as_str);
                (&c.name, above.collect(), methods_of(&c.members))
            }
            Item::Trait(t) => (&t.name, Vec::new(), methods_of(&t.members)),
            Item::Interface(i) => {
                let above = i.extends.iter().map(String::as_str);
                (&i.name, above.collect(), i.methods.iter().collect())
            }
            _ => continue,
        };
        let mut row = TypeRow {
            above,
            ..TypeRow::default()
        };
        for f in methods {
            row.methods.entry(f.name.as_str()).or_default().push(f);
        }
        out.insert(name, row);
    }
    out
}

fn methods_of(members: &[ClassMember]) -> Vec<&FunctionDecl> {
    let mut out = Vec::new();
    for m in members {
        if let ClassMember::Method(f) = m {
            out.push(f);
        }
    }
    out
}

/// Every type above `ty`, each once.
pub(super) fn supertypes<'p>(
    ty: &str,
    types: &BTreeMap<&'p str, TypeRow<'p>>,
) -> BTreeSet<&'p str> {
    let mut seen = BTreeSet::new();
    let mut queue: Vec<&'p str> = types.get(ty).map_or(Vec::new(), |t| t.above.clone());
    while let Some(t) = queue.pop() {
        if seen.insert(t) {
            queue.extend(
                types
                    .get(t)
                    .into_iter()
                    .flat_map(|r| r.above.iter().copied()),
            );
        }
    }
    seen
}
