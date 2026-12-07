# CLASS-DECL-ORDER: the PHP leg declares every type after what it needs (2026-12-06) Plan

> Recorded in table A by the 6C of SORTWITH-PANIC; taken in the away window (autonomous; cloud branch
> `claude/exciting-keller-qz3uq7`). `class C extends B`, `open class B extends A`, `open class A`, in that order, run on
> `phg run` and `--tree-walker` and stop PHP 8.6 and 8.5 with `Class "B" not found`: PHP declares a type when execution
> reaches it and hoists only one with no parent and no interface, and the transpiler emitted source order. Probed shapes
> that fail: a chain child-first, a class implementing an interface that extends a later one, a class whose later parent
> implements a later interface, and across packages (`Acme\Kid extends \Zed\Base`, `namespace Acme` emitted first).
> Shapes that already ran: a parentless parent, a trait used before its declaration, a multi-parent class (`extends P, Q`).

## Status
| # | Step | Size | State | Evidence |
|---|---|---|---|---|
| 1 | `src/transpile/decl_order.rs`: `stable_topo_order` (Kahn, smallest key first, a cycle broken at the smallest remaining key) and `type_decl_edges` (class after its parents, interfaces and traits; interface after its parents); the flat emit walks `flat_item_order`; the namespaced emit orders every bucketed item by (bucket, source) and emits runs of one namespace as blocks, the alias skip set and overload groups still read the whole bucket | M | done | the three regressions red first with `Class "B" not found`, `Class "Zed\Base" not found` and the order assertion, green after; 4 unit tests (forward edges keep key order, a backward edge, ties and a cycle, 39 random DAGs) |
| 2 | OVERLOAD-DISPATCH-ORDER (found by the re-probe, P1): the dispatcher order uses `instanceof_table` (the backends' oracle; `class_implements` had interfaces only) and `stable_topo_order` over `dominates` | S | done | `overload_dispatch_tests_the_most_specific_overload_first` red first (`BBXbbx`), green after; the oracle alone does not fix it (`f(X)` between `f(B)` and `f(A)`), nor the order alone |
| 3 | Sabotage, corpus, gate | S | done | mutants D1 (no `implements` edge), D2 (no interface `extends` edge: red only once the test's parent interface itself extended a later one, which it now does), D3 (namespaced path in bucket order), D4 (source-order key reversed), D5 (flat path in source order), D6 (overloads back on the stable sort), D7 (oracle back to interfaces only), D8 (cycle fallback dropped) all red, restored byte-exact; every example transpiled with the old and new binary: 328 of 359 files identical, 22 fail on both, 9 changed (the 3 entry points agree on vm, tw, php8.6, php8.5; the 6 others are library files with no entry); overload sets of 21, 40 and 64 over child-first class chains, declared shuffled and called on every class, agree on all four legs (the old binary stops PHP on the 21); the full gate below |
| 4 | SSOT: SLICE-STATE (row closed, VARIANCE-FORWARD-CLASS added), CHANGELOG, DEC-605 PENDING | S | done | doc-guards green |

## Decisions Log
- [2026-12-06 21:05] ASSUMED (review): every type is ordered after what it extends, implements or uses, whether or not PHP would hoist the parent, with source order as the tie-break - because a rule that tracks PHP's hoisting would be a second model of PHP to keep right, and the tie-break keeps every already-ordered program byte-identical (328 of 359 example files unchanged). Alternatives: edges only to non-hoistable parents (fewer moved declarations, more PHP knowledge in the emit).
- [2026-12-06 21:05] ASSUMED (review): the transpiler's overload oracle is seeded from instanceof_table, the backends' own table, rather than adding parent classes to class_implements - because the field had one reader (the dispatch order) and one table for all legs cannot drift. Alternatives: extend class_implements (it has other readers via collect.rs:179).

## Residuals (queued, not this row)
- VARIANCE-FORWARD-CLASS (table A, PENDING DEC-605): an override narrowing its return type to a class declared later stops PHP in any order when the classes form a cycle; the acyclic shape needs signature edges.
- GENERIC-INFERRED-RECEIVER, GENERIC-INTERFACE-RECEIVER, R9-CJ-4 (the cursor).
