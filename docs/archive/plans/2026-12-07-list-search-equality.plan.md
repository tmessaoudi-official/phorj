> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# LIST-CONTAINS-INSTANCES: the list searches compare by value on the PHP leg (2026-12-07) Plan

> Table A, P1; taken in the away window (autonomous; cloud branch `claude/exciting-keller-qz3uq7`).
> `List.contains([new Pt(1)], new Pt(1))` printed `true` on `phg run` and `--tree-walker` and `false` on PHP 8.6: the
> searches lowered to PHP's strict `in_array`/`array_search`, which is identity on two instances. Probed on the release
> binary: the same strict search was scale-sensitive on two decimals (`List.indexOf([1.50d, 2.0d], 2d)` gave `-1`),
> order-sensitive on two maps, found a closure that `eq_val` says equals nothing, and covered `lastIndexOf`,
> `unique`, `difference`, `intersection` and `Map.containsValue`. `Set` is not in this class: a `Set` holds only
> int, bool and string natively (its gap is SET-ELEMENT-KIND).

## Status
| # | Step | Size | State | Evidence |
|---|---|---|---|---|
| 1 | `src/transpile/runtime_php_search.rs`: `native_php` picks the comparison from the element and needle kinds by `emit_eq`'s rule (string or scalars: strict, byte-identical; a `decimal` anywhere: `==`; else `__phorj_eq`) and passes it as `$m`; one `__phorj_search` helper; the five list helpers moved here from `runtime_php.rs` (which shrinks by 49 lines), each with `$m = 0`; `call.rs` calls `native_php` in place of the closure (same line count); `__phorj_search` classified bucket 1 | M | done | `list_searches_use_value_equality_on_every_leg`, `list_searches_use_value_equality_across_packages`, `list_search_comparison_follows_the_element_kind`: mutant L0 (the old strict behaviour) reddens all three, i.e. red first for the stated reason; green after |
| 2 | Sabotage, corpus, gate | S | done | mutants L0-L6 (old behaviour, always structural, always loose, no `uses_eq` gate, last index not reversed, difference inverted, loose compare made strict) all red, restored byte-exact; corpus and gate in the commit message |
| 3 | SSOT: KNOWN_ISSUES (FIXED, residuals carried; DECIMAL-EQ-PRECISION and SET-ELEMENT-KIND recorded; DECIMAL-ORDER's "equality is not affected" refuted), SLICE-STATE, CHANGELOG, DEC-606 PENDING | S | done | doc-guards |
| 4 | 6C follow-ups: enums (unit and payload), tuples, nested lists and the pipe form tested; DECIMAL-EQ-PRECISION states that the searches newly take the loose compare for two same-scale decimals | S | done | `list_searches_on_enums_tuples_and_nested_lists_agree`: red under L0 (the old strict search was identity on an enum variant too) and L3, green on PHP 8.6 and 8.5; no other emitter of a native's PHP text in `src/transpile/` (grep) |

## Decisions Log
- [2026-12-07 01:20] ASSUMED (review): the search comparison follows emit_eq's operand-kind rule (a decimal anywhere: loose ==; a string or scalars on both sides: strict; else __phorj_eq), so the list searches and == cannot disagree and their residuals (DEC-557 erased decimal, DECIMAL-EQ-PRECISION) stay one set, fixed together - because a second rule would be a second model of equality on the PHP leg. Alternatives: bccomp for a pure decimal element kind now (fixes DECIMAL-EQ-PRECISION for lists only, ahead of the Q-0908-3 ruling DECIMAL-ORDER waits on).
- [2026-12-07 01:20] ASSUMED (review): SET-ELEMENT-KIND is graded P0 (proposed) by the ratified rubric's letter (the default engine faults on a program that checks clean) and DECIMAL-EQ-PRECISION P1 (proposed; the PHP leg only); SET-ELEMENT-KIND awaits DEC-606 and DECIMAL-EQ-PRECISION awaits Q-0908-3 with DECIMAL-ORDER, so neither blocks on its own (north-star rule 1). Alternatives: P1 for SET-ELEMENT-KIND on the reading that the Set contract excludes it (only a code comment says so).

## Residuals (queued, not this row)
- DECIMAL-EQ-PRECISION (table A, P1 proposed): two decimals that differ past ~15 significant digits are `==` on PHP, and so equal in the list searches too; the `bccomp` trade of Q-0908-3, with DECIMAL-ORDER.
- SET-ELEMENT-KIND (table A, P0 proposed, PENDING DEC-606).
- STRING-EQ-DECIMAL-ERASED (DEC-557, disclosed): a `List<T>` search inside an erased generic body compares a decimal by scale.
