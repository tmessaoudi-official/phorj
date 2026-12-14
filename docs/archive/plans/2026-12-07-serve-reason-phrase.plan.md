> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# SERVE-REASON-PHRASE: `Response.reason` names every registered HTTP status (2026-12-07) Plan

> Table A, P1; taken in the away window (autonomous; cloud branch `claude/exciting-keller-qz3uq7`).
> `Response.reason` (`Core.Http` prelude) named only 200, 400 and 404, so `Response.text(302, …)` serialized as
> `HTTP/1.1 302 Internal Server Error` on every leg. The table is generated from the IANA HTTP status-code registry
> (CSV fetched 2026-12-07), cross-checked against Python's `http.HTTPStatus`: the three differences are 104 (a
> temporary registration that expired 2026-11-13: left out), 418 (the registry says "(Unused)": left out) and 510
> (the registry's "(OBSOLETED)" note dropped from the phrase).

## Decisions Log
- [2026-12-07 02:17] ASSUMED (review): an unregistered status code has an EMPTY reason phrase (HTTP/1.1 299 , the separating space kept) - because RFC 9112 section 4 makes the phrase optional (status-code SP [reason-phrase]) and a client must ignore it, so an empty phrase invents nothing; advisor() agreed (3C round 1) and the test pins it, so flipping it is one line. Alternatives: a fixed 'Unknown' phrase; a phrase per class ('Client Error').
- [2026-12-07 02:30] ASSUMED (review): 104 (Upload Resumption Supported) is left out and gets the empty phrase - because the registry row itself says 'TEMPORARY - registered 2024-11-13, extension registered 2025-09-15, expires 2026-11-13', a date already past on 2026-12-07 (my reading of the row; the registry still lists it). Alternatives: include it until IANA removes the row.
- [2026-12-07 02:30] ASSUMED (review): 418 follows the IANA registry ('(Unused)', empty phrase), not Python's http.HTTPStatus (I'm a Teapot) - because the registry is the normative source RFC 9110 points at and RFC 9110 section 15.5.19 reserves 418 as unused. Alternatives: 'I'm a Teapot' as most HTTP libraries send.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Split the head of `http_prelude.rs` (311 lines, over the soft cap) into `http_header_prelude.rs`, first in `Core.Http`'s `srcs`; 24 HTTP examples transpile byte-identically on the old and new binaries | S | done | 32e96dfe | src/cli/http_header_prelude.rs src/cli/http_prelude.rs src/cli/preludes.rs |
| 2 | `Response.reason`: the 61 registered codes, 200 first then one class test; unregistered code: empty phrase; test `response_reason_names_every_registered_status` (every code plus 0, 99, 104, 199, 299, 306, 418, 427, 600, 1000, -1 and two serialized status lines) red first, green after; mutants S1-S4 red | M | done | b0bbfc68 | src/cli/http_prelude.rs tests/differential.rs |
| 3 | `examples/web/handler.phg` fallback empty; records (KNOWN_ISSUES, SLICE-STATE, CHANGELOG, DEC-607 PENDING for SERVE-STATUS-RANGE); `playground/web/examples.js` regenerated for the example | S | done | b0bbfc68 | examples/web/handler.phg KNOWN_ISSUES.md docs/plans/SLICE-STATE.md |
<!-- /progress-block -->
### Known issues
- SERVE-STATUS-RANGE (table D, PENDING DEC-607): a status outside 100..599 is written as given.
- Perf: a serialize-only loop (2/3 of responses 404 or 500) measured 0.214 s before and 0.218 s after (median of 15
  alternating runs pinned to one core); the ratio against PHP is OWED to the PC's microbench leg.
