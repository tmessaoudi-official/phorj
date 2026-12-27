//! Where the answer PHP does not keep is missing for an instance of a class that extends a generic one.
//!
//! `prices.add(1.5d)` says what `T` is, `prices.show()` does not, and the instance cannot hold it: the next
//! call may bind another type (DEC-882). So one call that says something PHP does not know means that every
//! other one an instance of that class may be reached through is one PHP cannot answer. Classes that no
//! instance shares keep apart: a list of prices does not get in the way of a list of ints.

use super::heir_bounds::HeirFacts;
use super::heir_reach::Reach;
use crate::ast::{instanceof_table, Program};
use std::collections::{BTreeSet, HashSet};

/// The classes and interfaces an instance can be seen as, one set for each class.
pub(super) struct Kin(Vec<BTreeSet<String>>);

impl Kin {
    pub(super) fn of(program: &Program) -> Kin {
        let table = instanceof_table(program).into_iter();
        Kin(table
            .map(|(class, supers)| supers.into_iter().chain([class]).collect())
            .collect())
    }

    /// What an instance of one of `classes` can be seen as.
    fn all<'a>(&'a self, classes: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
        let shares = |kin: &&BTreeSet<String>| kin.iter().any(|c| classes.contains(&**c));
        let mut all: BTreeSet<&str> = classes.clone();
        all.extend(self.0.iter().filter(shares).flatten().map(String::as_str));
        all
    }
}

/// Whether a body among `needing` runs where nothing says what a type parameter of a parent is.
///
/// `told`: the sites that say something PHP does not know. `said`: whether a site says what it is: true of
/// its arguments, but another call may have put something else in the instance.
pub(super) fn missing(
    heirs: &HeirFacts,
    kin: &Kin,
    reach: &Reach,
    told: &[usize],
    said: impl Fn(usize) -> bool,
    needing: &HashSet<&str>,
) -> bool {
    if told.is_empty() || needing.is_empty() {
        return false;
    }
    let of = |site: &usize| heirs.through.get(site).into_iter().flatten();
    let classes = told.iter().flat_map(of).map(String::as_str).collect();
    let kin = kin.all(&classes);
    let seen_as = |classes: &BTreeSet<String>| classes.iter().any(|c| kin.contains(&**c));
    let held: HashSet<&str> = (needing.iter().copied())
        .filter(|name| reach.asks_this(name))
        .collect();
    let read = |at: usize| !held.is_empty() && reach.runs(at, &held);
    told.iter().any(|at| reach.runs(*at, needing))
        || (heirs.through.iter())
            .any(|(at, by)| seen_as(by) && reach.runs(*at, needing) && (!said(*at) || read(*at)))
}
