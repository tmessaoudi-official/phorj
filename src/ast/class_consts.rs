//! The constants of every class, as written and as values: its own, its traits' and its parents'.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// A constant as the program writes it.
#[derive(Debug, Clone, Copy)]
pub struct ConstDecl<'a> {
    pub modifiers: &'a [Modifier],
    pub ty: &'a Type,
    pub init: Option<&'a Expr>,
    /// The class or trait it is written in.
    pub origin: &'a str,
}

/// The names of each class or trait, with the constant each one is.
type Table<'a> = BTreeMap<&'a str, BTreeMap<&'a str, ConstDecl<'a>>>;

struct Consts<'a> {
    /// What each class and trait writes itself.
    own: Table<'a>,
    /// Its traits, then its parents.
    above: BTreeMap<&'a str, Vec<&'a str>>,
    done: Table<'a>,
}

impl<'a> Consts<'a> {
    fn write(&mut self, origin: &'a str, members: &'a [ClassMember]) {
        let own = members.iter().filter_map(|m| match m {
            ClassMember::Field {
                modifiers,
                name,
                ty,
                init,
                ..
            } if modifiers.contains(&Modifier::Const) => Some((
                name.as_str(),
                ConstDecl {
                    modifiers,
                    ty,
                    init: init.as_ref(),
                    origin,
                },
            )),
            _ => None,
        });
        self.own.insert(origin, own.collect());
    }

    /// Every constant of `c`; the nearest text of a name wins.
    fn flatten(
        &mut self,
        c: &'a str,
        seen: &mut BTreeSet<&'a str>,
    ) -> BTreeMap<&'a str, ConstDecl<'a>> {
        // Each class once: a class reached along many paths is as costly as one reached along one.
        if let Some(known) = self.done.get(c) {
            return known.clone();
        }
        if !seen.insert(c) {
            return BTreeMap::new(); // an `extends` cycle: `E-MI-CYCLE` is reported elsewhere
        }
        let mut acc = self.own.get(c).cloned().unwrap_or_default();
        for up in self.above.get(c).cloned().unwrap_or_default() {
            for (name, k) in self.flatten(up, seen) {
                acc.entry(name).or_insert(k);
            }
        }
        seen.remove(c);
        self.done.insert(c, acc.clone());
        acc
    }
}

/// `(class, NAME)` to the constant's text: a class's own constants and those it gets through `extends` and
/// from `use`d traits. Its own text wins, then its traits', then its parents'.
pub fn class_const_decls(program: &Program) -> BTreeMap<(String, String), ConstDecl<'_>> {
    const_decls(program, false)
}

/// [`class_const_decls`]; `traits`: those of each trait too, under the trait's own name.
fn const_decls(program: &Program, traits: bool) -> BTreeMap<(String, String), ConstDecl<'_>> {
    let mut consts = Consts {
        own: BTreeMap::new(),
        above: BTreeMap::new(),
        done: BTreeMap::new(),
    };
    for item in &program.items {
        match item {
            Item::Class(c) => {
                consts.write(&c.name, &c.members);
                let traits = c.uses.iter().map(|u| u.name.as_str());
                let parents = c.extends.iter().map(String::as_str);
                consts
                    .above
                    .insert(&c.name, traits.chain(parents).collect());
            }
            Item::Trait(t) => consts.write(&t.name, &t.members),
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    for item in &program.items {
        let of = match item {
            Item::Class(c) => &c.name,
            Item::Trait(t) if traits => &t.name,
            _ => continue,
        };
        for (name, k) in consts.flatten(of, &mut BTreeSet::new()) {
            out.insert((of.clone(), name.to_string()), k);
        }
    }
    out
}

/// The flattened **class-constant** table (Feature A): for each `(class, NAME)` the constant's literal
/// `Value` and its declared `Type`, from [`class_const_decls`]. A subclass reaches an inherited constant
/// through its **own** name (`Sub.MAX` resolves even when `MAX` is declared on a parent), matching PHP.
///
/// The interpreter inlines the `Value`, the compiler emits `Op::Const` and derives the operand `CTy` from
/// the `Type`; the transpiler reads the same declarations, so a constant cannot differ between the three.
/// The checker validates each initializer is a compile-time literal before any backend runs, so
/// `const_value` here is total (a checker-unreachable non-literal folds to `Unit`, like a static's).
pub fn class_consts(program: &Program) -> BTreeMap<(String, String), (crate::value::Value, Type)> {
    let value = |k: &ConstDecl<'_>| {
        k.init
            .and_then(crate::value::const_value)
            .unwrap_or(crate::value::Value::Unit)
    };
    // The methods of a trait no class uses are compiled too, and they may read its constants.
    const_decls(program, true)
        .into_iter()
        .map(|(key, k)| (key, (value(&k), k.ty.clone())))
        .collect()
}
