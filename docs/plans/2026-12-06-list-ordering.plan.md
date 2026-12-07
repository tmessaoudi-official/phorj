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
| 1 | `stable_order` (`src/native/list_order.rs`): a stable natural merge sort by index (runs ascending or strictly descending, short runs extended to 16 by insertion, an ordered pair of runs not merged); `sort`, `sortDescending`, `sortWith` go through it; `natural_cmp` moves with them (`list.rs` 657 → 584 lines) | M | done | `sort_with_a_non_total_comparator_never_aborts` red before (rc=101), green after; unit tests `stable_order_matches_std_stable_sort_for_a_total_order` (n 0..300, ties) and `..._survives_a_comparator_that_is_not_a_total_order` (4 comparators, a permutation each) |
| 2 | Sabotage, perf, corpus | S | done | M1 (std `sort_by` back) red on the panic test; M2, M3 (ties unstable) and M4 (merge skipped) red on the stability test; restored byte-exact. first version: `spaceshipsort` 108.6 → 104.3 ms, natural sort 44.4 → 36.0 ms (random input only); the 4 sort examples agree on vm, tw, php8.6, php8.5 |
| 4 | 6C finding: the first version was 5-10x slower than std on sorted and reversed input (`sortWith` + `sort` over 5 000 ints: 14 ms with std, 70 ms sorted, 140 ms reversed), and the claim that the comparator call sequence matched `usort` up to 16 elements was false. Made adaptive (natural runs, merge skip, the first ascending pair asked once) and the claim restated from measurement | M | done | `stable_order_is_linear_on_sorted_and_reversed_input` red first (28 047 calls on 5 000 sorted), green; `..._on_structured_shapes`; mutants M1-M7 red (M5, the merge skip, after a block-reversed shape was added; M7 the duplicate first call); std vs adaptive: sorted/reversed 14.1-14.4 → 14.6-14.7 ms, `spaceshipsort` 93.5 → 91.0, natural sort 46.4 → 41.8 |
| 3 | SSOT: SLICE-STATE (closed + three new table-A rows), CHANGELOG, DEC-603/604 PENDING, gate | S | done | nextest --all-features 3837 passed (PHP 8.6), clippy both legs, fmt, release build, doc-guards green |

## Decisions Log
- [2026-12-06 19:06] ASSUMED (review): the comparator receives the EARLIER element first (cmp(earlier, later) == Greater swaps) — because that is usort's argument order (the same pairs in the same order for [5,3,9,1,7,2]; CORRECTED by the 6C: the sequence matches only for some inputs, measured 2026-12-06 over 39 inputs, n = 2 to 32: the sequence equals `usort`'s for every already-sorted input up to 16 elements (n - 1 calls on both), for n = 2 and for a shuffled n = 3, and differs for reversed input from n = 3 and for most other inputs (32 reversed: 31 calls natively, 104 on PHP; 32 shuffled: 168 and 138)). Alternatives: the later element first (std's insertion-sort convention), which printed pairs reversed against PHP.
- [2026-12-06 19:06] ASSUMED (review): an index merge sort with insertion runs of 16 replaces std's sort_by, not a catch_unwind around it or a total wrapper of the user comparator — because a panic must never be the control path, and wrapping cannot make a user comparator total; measured not slower (spaceshipsort 108.6 → 104.3 ms, natural sort 44.4 → 36.0 ms; CORRECTED by the 6C: random input only, 5-10x slower sorted or reversed, now a natural merge sort within 4% of std there, see step 4). Alternatives: catch_unwind (panics remain, abort under panic=abort), a zend_sort mirror (DEC-603's option a, needs a ruling).

## Residuals (queued, not this row)
- R9-AE-8: inside a sort `-0.0` and `0.0` are equal on PHP; `min`/`max`/`minBy`/`maxBy` follow PHP's `<=>` (NaN is Greater both ways) and the helper's first-wins loop; the native `decimal` arm. The NaN placement inside a sort is DEC-603's.
- SORT-ALGORITHM-PARITY (PENDING DEC-603), LIST-DECIMAL-ORDER (PENDING DEC-604), GENERIC-INTERFACE-RECEIVER.
