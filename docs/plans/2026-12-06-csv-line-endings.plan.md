# R9-CJ-4 CSV-TRAILING-CR: `Csv.parse` follows `str_getcsv` on line endings (2026-12-06) Plan

> Defect-queue row R9-CJ-4 (P1, ratified): "a field ending in `\r` has a different length on the PHP leg". Taken in the
> away window (autonomous; cloud branch `claude/exciting-keller-qz3uq7`). The module's contract is `str_getcsv` parity
> (`src/ext/csv/natives.rs` module doc, `examples/README.md` row), so the native parser follows PHP. Probes (`php -n`
> 8.6 and 8.5 identical, C.UTF-8 locale): `str_getcsv` cuts ONE line ending off the row (its
> `lookup_trailing_spaces`, which cuts only `\r\n`, `\n` or `\r`), one more off every unquoted field, puts the
> row's line ending back into an unterminated quoted field, and skips any C `isspace` byte before an opening quote.
> The fuzz found the whitespace half: 866 of 3001 random rows disagreed before the fix.

## Status
| # | Step | Size | State | Evidence |
|---|---|---|---|---|
| 1 | `parse_row`: `cut_line_end` on the row and on each unquoted field, `is_c_space` before a quote, the unterminated quote keeps the cut line end; the PHP emission tests `str_getcsv`'s result for `[null]` instead of the input for `""` | S | done | `csv_parse_cuts_line_endings_like_php` (PHP leg), `parse_cuts_line_endings_like_php` and `parse_skips_any_c_space_before_a_quote` (30 expectations, each checked against `php -n` 8.6 first) red first (`a\r`, the `\f"a"` row unquoted), green after; mutants C1-C5 (no row cut, no field cut, space and tab only, unterminated quote drops the line end, the emission keeps `[null]`) all red; random rows (an alphabet of `a , " space \t \r \n \v \f é b`, up to 20 bytes plus a random line ending) on vm, tree-walker, PHP 8.6 and 8.5: 2302 of 3001 disagreed on the old binary, 0 of 9003 over three seeds after |
| 2 | SSOT: SLICE-STATE (row closed), CHANGELOG, the module doc, the test header and `examples/README.md` (which also said `[""]` for an empty row: it is `[]`) | S | done | doc-guards green |

## Decisions Log
- [2026-12-06 22:01] ASSUMED (review): A row that is only a line ending (\r, \n, \r\n) parses to zero fields, like the empty row, because str_getcsv gives [null] for exactly those rows and the ruled deviation already maps an empty row's [null] to [] so the type stays List<string> (the only option consistent with it; advisor agreed in the 3C). Alternatives: [""] (one empty field), refusing such rows.
- [2026-12-06 22:01] ASSUMED (review): The native parser follows str_getcsv (cuts line endings, skips C whitespace before a quote) rather than PHP following the native leg, because the module's recorded contract is str_getcsv parity (natives.rs module doc, examples/README.md row: every quirk pinned to php -n). Alternative: record it PENDING as an RFC-4180 question.

## Residuals
- None for this row. Multi-row parsing stays deferred (module doc).
