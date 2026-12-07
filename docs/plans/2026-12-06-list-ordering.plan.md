# SORTWITH-PANIC: a `Core.List` sort never aborts on a comparator that is not a total order (2026-12-06) Plan

> Found while probing R9-AE-8 (list ordering of `-0.0` and NaN) in the away window (autonomous; cloud branch
> `claude/exciting-keller-qz3uq7`). `List.sortWith(xs, function(float a, float b): int { return a <=> b; })` over 60
> floats with a NaN every 7th element exited 101 on `phg run` and `--tree-walker` (`smallsort.rs`: "user-provided
> comparison function does not correctly implement a total order"); PHP 8.6 and 8.5 print an order. Graded P0 (a crash:
> the no-crash contract, `docs/INVARIANTS.md`), so it went before R9-AE-8 itself. Root cause, read in the code and
> reproduced: every `Core.List` sort called std's `sort_by`, which may panic on a non-total comparator since Rust 1.81.

## Status
| # | Step | Size | State | Evidence |
|---|---|---|---|---|
| 1 | `stable_order` (`src/native/list_order.rs`): a stable merge sort over insertion-sorted runs of 16, by index; `sort`, `sortDescending`, `sortWith` go through it; `natural_cmp` moves with them (`list.rs` 657 → 584 lines) | M | done | `sort_with_a_non_total_comparator_never_aborts` red before (rc=101), green after; unit tests `stable_order_matches_std_stable_sort_for_a_total_order` (n 0..300, ties) and `..._survives_a_comparator_that_is_not_a_total_order` (4 comparators, a permutation each) |
| 2 | Sabotage, perf, corpus | S | done | M1 (std `sort_by` back) red on the panic test; M2, M3 (ties unstable) and M4 (merge skipped) red on the stability test; restored byte-exact. `spaceshipsort` 108.6 → 104.3 ms, natural sort 44.4 → 36.0 ms (7 interleaved runs, same accumulators); the 4 sort examples agree on vm, tw, php8.6, php8.5 |
| 3 | SSOT: SLICE-STATE (closed + three new table-A rows), CHANGELOG, DEC-603/604 PENDING, gate | S | done | nextest --all-features 3837 passed (PHP 8.6), clippy both legs, fmt, release build, doc-guards green |

## Decisions Log
- [2026-12-06 19:06] ASSUMED (review): the comparator receives the EARLIER element first (cmp(earlier, later) == Greater swaps) — because that is usort's argument order: [5,3,9,1,7,2] with a printing comparator now prints the same pairs in the same order on all three legs up to 16 elements. Alternatives: the later element first (std's insertion-sort convention), which printed pairs reversed against PHP.
- [2026-12-06 19:06] ASSUMED (review): an index merge sort with insertion runs of 16 replaces std's sort_by, not a catch_unwind around it or a total wrapper of the user comparator — because a panic must never be the control path, and wrapping cannot make a user comparator total; measured not slower (spaceshipsort 108.6 → 104.3 ms, natural sort 44.4 → 36.0 ms). Alternatives: catch_unwind (panics remain, abort under panic=abort), a zend_sort mirror (DEC-603's option a, needs a ruling).

## Residuals (queued, not this row)
- R9-AE-8: inside a sort `-0.0` and `0.0` are equal on PHP; `min`/`max`/`minBy`/`maxBy` follow PHP's `<=>` (NaN is Greater both ways) and the helper's first-wins loop; the native `decimal` arm. The NaN placement inside a sort is DEC-603's.
- SORT-ALGORITHM-PARITY (PENDING DEC-603), LIST-DECIMAL-ORDER (PENDING DEC-604), GENERIC-INTERFACE-RECEIVER.
