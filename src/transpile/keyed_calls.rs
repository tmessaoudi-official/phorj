//! A call the checker chose an overload for (DEC-824, `ast::call_key`), on PHP. A free, static or
//! `parent` call names the chosen member, `m__ovl_<Owner>_<types>`. So does a call on a value when every
//! class answers it with one declaration; when a subclass answers it with its own, each class that
//! answers it anew has a small method `m__sel_<types>` that runs its member, and the call names that.

use super::overload_names::{ident, member_names};
use super::*;
use crate::ast::{is_iface_key, split_key};
use std::collections::BTreeMap;

/// A method body: its PHP name, and whether that name belongs to this one declaration.
#[derive(Clone)]
struct Body {
    php: String,
    own: bool,
}

/// What a class answers a keyed call with: the declaration, and how PHP reaches it.
#[derive(Clone)]
struct Answer {
    /// Where the declaration is: its class or trait, and its position in the source.
    decl: (String, usize),
    body: Body,
    arity: usize,
    runs: bool,
}

/// How PHP makes the keyed calls of a program.
#[derive(Default)]
pub(super) struct KeyedCalls {
    /// Keyed free-function name to the chosen member's PHP name, without its namespace.
    free: BTreeMap<String, String>,
    /// Keyed method name to each class's answer.
    answers: BTreeMap<String, BTreeMap<String, Answer>>,
    /// Keyed method name to its selector method, when classes answer it differently or the receiver
    /// may be a hand-written PHP object.
    selectors: BTreeMap<String, String>,
}

impl KeyedCalls {
    fn add_selectors(&mut self) {
        let mut taken: HashSet<String> = HashSet::new();
        for (called, answers) in &self.answers {
            let (name, key) = split_key(called);
            let key = key.unwrap_or_default();
            let mut decls = answers.values().map(|a| &a.decl);
            let first = decls.next();
            if !is_iface_key(key) && decls.all(|d| Some(d) == first) {
                continue;
            }
            let types = key.trim_matches(|c| matches!(c, '@' | '(' | ')'));
            let base = format!("{name}__sel_{}", ident(types));
            let mut php = base.clone();
            let mut n = 1;
            while !taken.insert(php.to_ascii_lowercase()) {
                n += 1;
                php = format!("{base}_{n}");
            }
            self.selectors.insert(called.clone(), php);
        }
    }
}

impl Transpiler {
    /// Index the keyed calls of `program`; after `collect`, whose tables name the members.
    pub(super) fn collect_keyed_calls(&mut self, program: &Program) {
        let mut calls = KeyedCalls::default();
        let mut free: BTreeMap<&str, Vec<&FunctionDecl>> = BTreeMap::new();
        for it in &program.items {
            match it {
                Item::Function(f) if !f.foreign => free.entry(&f.name).or_default().push(f),
                Item::Class(c) => self.keyed_methods(&c.name, &c.members, &mut calls),
                Item::Trait(t) => self.keyed_methods(&t.name, &t.members, &mut calls),
                _ => {}
            }
        }
        for (name, set) in free {
            let members = member_names(last_segment(name), None, &set);
            for (f, php) in set.iter().zip(members) {
                for (_, called) in f.answers.iter().filter(|(class, _)| class.is_empty()) {
                    calls.free.insert(called.clone(), php.clone());
                }
            }
        }
        calls.add_selectors();
        self.keyed = calls;
    }

    fn keyed_methods(&self, holder: &str, members: &[ClassMember], calls: &mut KeyedCalls) {
        let mut sets: BTreeMap<&str, Vec<&FunctionDecl>> = BTreeMap::new();
        for m in members {
            if let ClassMember::Method(f) = m {
                sets.entry(&f.name).or_default().push(f);
            }
        }
        for (name, set) in sets {
            if set.iter().all(|f| f.answers.is_empty()) {
                continue;
            }
            let own = set.len() > 1 || self.set_above(holder, name);
            let members = member_names(name, Some(holder), &set);
            for (f, member) in set.iter().zip(members) {
                for (class, called) in &f.answers {
                    let body = if own {
                        Body {
                            php: member.clone(),
                            own,
                        }
                    } else {
                        Body {
                            php: split_key(called).0.to_string(),
                            own,
                        }
                    };
                    let answer = Answer {
                        decl: (holder.to_string(), f.span.start),
                        body,
                        arity: f.params.len(),
                        runs: !f.modifiers.contains(&Modifier::Abstract),
                    };
                    let all = calls.answers.entry(called.clone()).or_default();
                    all.insert(class.clone(), answer);
                }
            }
        }
    }

    /// The PHP name of the free function `name` calls, when `name` carries a key.
    pub(super) fn keyed_free(&self, name: &str) -> Option<String> {
        let member = self.keyed.free.get(name)?;
        let plain = split_key(name).0;
        let ns = &plain[..plain.len() - last_segment(plain).len()];
        Some(if self.namespaced && !ns.is_empty() {
            format!("\\{ns}{member}")
        } else {
            member.clone()
        })
    }

    /// The PHP name of the member a static or `parent` call runs, looked up in `classes`.
    pub(super) fn keyed_member(&self, classes: &[String], called: &str) -> String {
        let answers = self.keyed.answers.get(called);
        classes
            .iter()
            .find_map(|c| Some(answers?.get(c)?.body.php.clone()))
            .unwrap_or_else(|| split_key(called).0.to_string())
    }

    /// A keyed call on the value `o`.
    pub(super) fn keyed_value_call(&mut self, o: &str, called: &str, safe: bool) -> String {
        let (plain, key) = split_key(called);
        let arrow = if safe { "?->" } else { "->" };
        let Some(selector) = self.keyed.selectors.get(called).cloned() else {
            let one = self
                .keyed
                .answers
                .get(called)
                .and_then(|a| a.values().next());
            let name = one.map_or(plain, |a| &a.body.php);
            return format!("{o}{arrow}{name}");
        };
        if !key.is_some_and(is_iface_key) {
            return format!("{o}{arrow}{selector}");
        }
        // A class written in PHP implements the interface's method and knows no selector.
        self.tmp += 1;
        let t = format!("$__phorj_o{}", self.tmp);
        let null = if safe {
            format!("({t} = {o}) === null ? null : ")
        } else {
            String::new()
        };
        let value = if safe {
            t.clone()
        } else {
            format!("{t} = {o}")
        };
        format!("{null}[{value}, \\method_exists({t}, '{selector}') ? '{selector}' : '{plain}']")
    }

    /// The selectors class `c` answers anew. `parent` is the class it extends on PHP, if it does.
    pub(super) fn emit_selectors(&mut self, c: &ClassDecl, parent: Option<&str>) {
        let mut lines = Vec::new();
        for (called, selector) in &self.keyed.selectors {
            let answers = &self.keyed.answers[called];
            let Some(a) = answers.get(&c.name).filter(|a| a.runs) else {
                continue;
            };
            let above = parent.and_then(|p| answers.get(p));
            if above.is_some_and(|p| p.decl == a.decl) {
                continue;
            }
            let args: Vec<String> = (0..a.arity).map(|i| format!("$a{i}")).collect();
            let args = args.join(", ");
            // A single method keeps its virtual call, so a PHP subclass that overrides it is reached.
            let run = if a.body.own { "self::" } else { "$this->" };
            lines.push(format!(
                "public function {selector}({args}) {{ return {run}{}({args}); }}",
                a.body.php
            ));
        }
        for l in lines {
            self.line(&l);
        }
    }
}
