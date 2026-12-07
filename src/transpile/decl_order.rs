//! Declaration order for the emitted PHP (CLASS-DECL-ORDER, OVERLOAD-DISPATCH-ORDER, 2026-12-06).
//!
//! PHP declares a class, interface or trait when execution reaches it, and hoists only a type with no
//! parent and no interface: `class C extends B` emitted before a `B` that extends or implements
//! anything fatals with `Class "B" not found`, which the Phorj backends never do (they read the whole
//! program first). The transpiler therefore emits every type after the types it extends, implements
//! or uses. The same order fixes an overload dispatcher: its `if` chain must test every overload
//! before the ones it is more specific than, and a stable sort over that partial order (incomparable
//! pairs answering `Equal`) could leave `f(B)` ahead of `f(A)` for `A extends B`.
//!
//! [`stable_topo_order`] is a Kahn order that always takes the ready node with the smallest key: when
//! every edge already points forward in key order, the result IS the key order, so a program the old
//! emit handled stays byte-identical.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::ast::{Item, Program};

/// The nodes `0..n` ordered so that `u` comes before `v` for every edge `(u, v)`, otherwise by `key`
/// (smallest first). A cycle (which the checker rejects for inheritance; dominance is a strict order)
/// cannot stop it: when no node is ready, the remaining node with the smallest key goes next.
pub(super) fn stable_topo_order<K: Ord + Copy>(
    n: usize,
    edges: &[(usize, usize)],
    key: impl Fn(usize) -> K,
) -> Vec<usize> {
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for &(u, v) in edges {
        if u != v {
            succ[u].push(v);
            indeg[v] += 1;
        }
    }
    let mut done = vec![false; n];
    let mut ready: BinaryHeap<Reverse<(K, usize)>> = (0..n)
        .filter(|&i| indeg[i] == 0)
        .map(|i| Reverse((key(i), i)))
        .collect();
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let next = match ready.pop() {
            Some(Reverse((_, i))) if done[i] => continue,
            Some(Reverse((_, i))) => i,
            // A cycle: break it at the smallest remaining key.
            None => match (0..n).filter(|&i| !done[i]).min_by_key(|&i| (key(i), i)) {
                Some(i) => i,
                None => break,
            },
        };
        done[next] = true;
        out.push(next);
        for &v in &succ[next] {
            indeg[v] -= 1;
            if indeg[v] == 0 && !done[v] {
                ready.push(Reverse((key(v), v)));
            }
        }
    }
    out
}

/// The declaration edges between `items` (indices into it): every class after its parents, the
/// interfaces it implements and the traits it uses; every interface after the interfaces it extends.
/// A name that is not declared in `items` (a foreign or built-in type) adds no edge.
pub(super) fn type_decl_edges(items: &[&Item]) -> Vec<(usize, usize)> {
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let name = match item {
            Item::Class(c) if !c.foreign => &c.name,
            Item::Interface(d) => &d.name,
            Item::Trait(t) => &t.name,
            Item::Enum(e) => &e.name,
            _ => continue,
        };
        by_name.insert(name.as_str(), i);
    }
    let mut edges = Vec::new();
    for (v, item) in items.iter().enumerate() {
        let deps: Vec<&str> = match item {
            Item::Class(c) if !c.foreign => c
                .extends
                .iter()
                .chain(&c.implements)
                .map(String::as_str)
                .chain(c.uses.iter().map(|u| u.name.as_str()))
                .collect(),
            Item::Interface(d) => d.extends.iter().map(String::as_str).collect(),
            _ => continue,
        };
        edges.extend(
            deps.into_iter()
                .filter_map(|d| by_name.get(d))
                .map(|&u| (u, v)),
        );
    }
    edges
}

/// The order in which the flat emit walks `program.items`: [`type_decl_edges`] over source order.
pub(super) fn flat_item_order(program: &Program) -> Vec<usize> {
    let items: Vec<&Item> = program.items.iter().collect();
    stable_topo_order(items.len(), &type_decl_edges(&items), |i| i)
}

#[cfg(test)]
#[path = "decl_order_tests.rs"]
mod tests;
