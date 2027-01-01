//! Which type parameters of a program an answer has to travel through (`carry_thread`): what each call
//! binds them to, and what follows from it.

use super::key_carry::{CarryId, KeyFacts};
use crate::ast::{Item, Program};
use std::collections::{HashMap, HashSet};

/// Which type parameters a read depends on.
#[derive(Default)]
pub(super) struct Needs {
    pub(super) read: Vec<CarryId>,
    /// A callee's parameter, and the caller's own ones it is bound to.
    pub(super) from: HashMap<CarryId, Vec<CarryId>>,
    /// Bound by some call to what PHP would not say.
    pub(super) told: HashSet<CarryId>,
    /// Bound to two answers at one call.
    pub(super) split: HashSet<CarryId>,
    pub(super) lost: bool,
    /// A type parameter that is none of the code that reads it (a value taken out of an instance whose class
    /// does not say what it is), and the callee's parameter it is bound to.
    pub(super) nowhere: Vec<(String, Option<CarryId>)>,
}

impl Needs {
    /// The parameters some call may tell something of, itself or through its caller's.
    pub(super) fn telling(&self, own: &KeyFacts) -> HashSet<CarryId> {
        let mut to: HashMap<&CarryId, Vec<&CarryId>> = HashMap::new();
        for (callee, callers) in &self.from {
            for caller in callers {
                to.entry(caller).or_default().push(callee);
            }
        }
        let first = self.told.union(&self.split).cloned().collect();
        spread(first, own, |id| {
            let to = to.get(id).into_iter().flatten();
            to.map(|id| (*id).clone()).collect()
        })
    }

    /// Those of [`Self::nowhere`] that a read depends on.
    pub(super) fn nowhere<'a>(
        &'a self,
        reached: &'a HashSet<CarryId>,
    ) -> impl Iterator<Item = &'a String> {
        let read = |to: &Option<CarryId>| to.as_ref().is_none_or(|to| reached.contains(to));
        let all = self.nowhere.iter();
        all.filter(move |(_, to)| read(to)).map(|(param, _)| param)
    }

    /// Whether `param` may be of an interface that extends a generic one, and some call tells it.
    pub(super) fn of_an_interface(&self, param: &str, program: &Program) -> bool {
        let names = |it: &Item| matches!(it, Item::Interface(i) if i.type_params.iter().any(|p| p == param));
        self.told.iter().any(|(_, p)| p == param) && program.items.iter().any(names)
    }

    /// The parameters a read depends on.
    pub(super) fn reached(&self, own: &KeyFacts) -> HashSet<CarryId> {
        self.asked(own, 0)
    }

    /// The same without the first `held` of them.
    pub(super) fn asked(&self, own: &KeyFacts, held: usize) -> HashSet<CarryId> {
        spread(self.read[held..].to_vec(), own, |id| {
            self.from.get(id).cloned().unwrap_or_default()
        })
    }

    /// The parameters to thread: none when nothing told reaches a read. `None`: two answers do.
    pub(super) fn solve(&self, mut needed: HashSet<CarryId>) -> Option<HashSet<CarryId>> {
        if self.lost || needed.iter().any(|id| self.split.contains(id)) {
            return None;
        }
        if needed.iter().all(|id| !self.told.contains(id)) {
            needed.clear();
        }
        Some(needed)
    }
}

/// `first`, what `next` leads to from there, and every other method a call of one may run.
pub(super) fn spread(
    first: Vec<CarryId>,
    own: &KeyFacts,
    next: impl Fn(&CarryId) -> Vec<CarryId>,
) -> HashSet<CarryId> {
    let (mut found, mut open) = (HashSet::new(), first);
    while let Some(id) = open.pop() {
        if !found.contains(&id) {
            open.extend(next(&id));
            let family = own.families.values().find(|f| f.contains(&id));
            open.extend(family.into_iter().flatten().cloned());
            found.insert(id);
        }
    }
    found
}
