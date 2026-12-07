use super::*;

#[test]
fn forward_edges_keep_the_key_order() {
    // Every edge already points forward: the order is the key order, untouched (byte-identity of a
    // program the old emit already ordered).
    let edges = [(0, 3), (1, 2), (2, 4), (0, 4)];
    assert_eq!(stable_topo_order(5, &edges, |i| i), vec![0, 1, 2, 3, 4]);
}

#[test]
fn a_backward_edge_moves_only_what_it_must() {
    // 0 needs 2 (a child declared before its parent): 2 moves up to just before 0's slot is freed,
    // and the unrelated 1 keeps its place ahead of both.
    assert_eq!(stable_topo_order(4, &[(2, 0)], |i| i), vec![1, 2, 0, 3]);
    // A chain declared child-first: C(0) extends B(1) extends A(2).
    assert_eq!(
        stable_topo_order(3, &[(1, 0), (2, 1)], |i| i),
        vec![2, 1, 0]
    );
}

#[test]
fn the_key_breaks_ties_and_a_cycle_cannot_stop_it() {
    // Keys group nodes (a namespace rank): within a rank, source order.
    let key = |i: usize| [1, 0, 1, 0][i];
    assert_eq!(stable_topo_order(4, &[], key), vec![1, 3, 0, 2]);
    // A cycle 0 -> 1 -> 0 plus a free node: every node is still emitted exactly once.
    let mut out = stable_topo_order(3, &[(0, 1), (1, 0)], |i| i);
    assert_eq!(out.len(), 3);
    out.sort_unstable();
    assert_eq!(out, vec![0, 1, 2]);
}

#[test]
fn every_edge_holds_on_random_acyclic_graphs() {
    let mut s: u64 = 7;
    let mut next = || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (s >> 33) as usize
    };
    for n in 1..40 {
        // A random DAG: edges only from a higher label to a lower one, so source order is often wrong.
        let edges: Vec<(usize, usize)> = (0..n * 2)
            .map(|_| (next() % n, next() % n))
            .filter(|(u, v)| u > v)
            .collect();
        let out = stable_topo_order(n, &edges, |i| i);
        let pos: Vec<usize> = {
            let mut p = vec![0; n];
            for (k, &i) in out.iter().enumerate() {
                p[i] = k;
            }
            p
        };
        assert_eq!(out.len(), n);
        for &(u, v) in &edges {
            assert!(pos[u] < pos[v], "n={n}: edge {u}->{v} broken in {out:?}");
        }
    }
}
