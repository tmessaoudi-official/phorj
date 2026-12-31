# G8 — `HtmlDocument`: parse HTML, its visible text, attributes, CSS selection (DEC-469, DEC-747 (a), DEC-749 (a))

Readiness plan row G8 (`docs/plans/2026-12-09-first-real-app-readiness.plan.md`), the port's last readiness row. The
application turns a fetched page into its visible text and reads a few attributes from it.

My understanding: build `HtmlDocument.parse(page)` with `.text()` (the visible text, DEC-747 (a)), `.select(sel)` /
`.selectOne(sel)` returning nodes, and `node.attribute(name): string?` / `node.text()`, plus the static
`Html.decodeEntities(s)`, on all three legs, the PHP leg through PHP's own `Dom\HTMLDocument`.
Key assumption: html5ever (Rust) and lexbor (PHP 8.4+'s `Dom\HTMLDocument`) build the same element tree for the
pages the port reads, since both implement the WHATWG tree-construction algorithm. The differential tests check it.
What would redirect me: a ruling that the PHP leg is excluded (Invariant 14 ladder case 2) instead of mapped.

## Status
| step | what | state |
|---|---|---|
| 0 | `dom` on the PHP leg: the three `php -n` harnesses (`tests/differential.rs`, `tests/conformance.rs`, `tests/lift_roundtrip.rs`) probe bcmath and dom and name each one not compiled in; the cloud setup installs `php<minor>-xml` and re-installs an environment cached without dom; CI's setup-php job names `dom`; test `the_hermetic_oracle_carries_bcmath_and_dom` | done (this commit) |
| A | admit `html5ever` 0.40 + `selectors` 0.43 under a default feature `html`; amend UNIFIED-SPEC § External dependency policy (a new domain row, the transitive tree disclosed); update every stated crate count (`Cargo.toml` is the SSOT; `tests/dependency_claims.rs`, `scripts/claude-config-guard.py` check them) | `html5ever` done (16 admitted, 13 default; policy row and the 2026-12-13 admission section; 12 lock entries); `selectors` waits on DEC-752 (2) |
| B | the DOM: our own `TreeSink` over an arena (no `markup5ever_rcdom`, which is a test sink), element preorder index, the visible-text walk over the HTML Standard's block list, `selectors::Element` for our nodes, a parse cache keyed by the source | partly done: sink (`src/ext/html/sink.rs`, every tree-changing default overridden, iterative drop), flattened arena with element preorder (`dom.rs`), visible text (`text.rs`); parity with PHP 8.6 and 8.5 `Dom\HTMLDocument` on 48 cases (`src/ext/html/tests.rs`); `selectors::Element` (waits on DEC-752) and the parse cache (step C) to build |
| C | natives + prelude types `HtmlDocument`, `HtmlNode` (import-gated, nothing in the wind), both Rust legs; checker signatures. Each native asks for the memory of the tree and the texts it builds before it builds them (`alloc::admit`, DEC-778), with a case in `tests/alloc_limit/outside.rs` | to build |
| D | transpile: `Dom\HTMLDocument::createFromString` + an emitted visible-text helper over the same block list + `querySelectorAll`; the preflight guard and the policy text per DEC-752 (1); `TIER1_PHP`'s doc names dom beside BCMath | to build |
| E | lift (PHP `Dom\HTMLDocument` calls to the Phorj surface, where one-to-one), LSP (hover, completion, signature help through the native catalog), both editors | to build |
| F | example `examples/html/visible-text.phg` + README row, differential cases (block boundaries, skipped elements, entities, nested selection, missing attribute), bench vs PHP's `Dom\HTMLDocument` (WIN-OR-FLAG), docs (FEATURES, CHANGELOG, KNOWN_ISSUES) | to build |

## Design
- **Values are data** (as `Regex` is): `HtmlDocument` = instance `{ source: string }`; `HtmlNode` = instance
  `{ source: string, index: int }`, `index` the element's position in document preorder. Every operation parses
  `source` through a per-thread cache keyed by the source (bounded, most recent first), so equality, printing and
  the PHP leg need no opaque handle. The PHP leg mirrors it: a helper keeps a `Dom\HTMLDocument` per source and finds
  the element by the same preorder index.
- **`text()`** (DEC-747 (a)): skip `script`, `style`, `noscript`, `template`; a whitespace boundary at every element
  the HTML Standard's rendering section displays as a block (the full list, one table shared by the Rust walk and the
  emitted PHP helper, so the two legs cannot drift); entities decoded once (the parser does it); whitespace collapsed
  (no-break spaces included) and trimmed. `HtmlNode.text()` is the same walk from that node.
- **`select(sel): List<HtmlNode>` / `selectOne(sel): HtmlNode?`**, on the document and on a node (descendants only).
  CSS selectors parsed by `selectors` (Level 4 subset it supports); an invalid selector is a fault, as a bad pattern
  is for `Regex` at run time (pick, PENDING below).
- **`attribute(name): string?`** — `null` when absent; names are ASCII-case-insensitive in HTML documents, as the DOM
  does.
- **`Html.decodeEntities(s): string`** — the HTML Standard's named and numeric references, as html5ever's tokenizer
  decodes them in text content.
- **Feature `html`, in the default build** (the port runs the released binary, as `http-client` since DEC-745);
  off for the wasm playground unless it compiles there (to be measured).

## Parity facts probed (PHP 8.6.0 and 8.5.13, `-n -d extension=dom`, 2026-12-13; `var/r9/p18/dom_probe.php`)
- PHP's `Dom\HTMLDocument` parses with **scripting disabled**: `<noscript><p>x</p></noscript><a href=u>t</a>` gives
  `html,head,noscript,body,p,a` (the `p` leaves the `noscript`). html5ever must run with `scripting_enabled: false`.
- `createFromString($html, LIBXML_NOERROR, 'UTF-8')`: the explicit `'UTF-8'` overrides a `<meta charset=iso-8859-1>`
  (`café` survives); the PHP leg always passes it, and `LIBXML_NOERROR` keeps parse errors off stdout.
- `getElementsByTagName('*')` does not enter `<template>` contents: the preorder index skips them on both legs.
- `section.querySelectorAll('div p')` matches a `div` ancestor outside `section` (count 1): plain
  `querySelectorAll` semantics, which `selectors` matching over the descendants gives too.
- An invalid selector throws `DOMException` ("Invalid selector …"): the emitted PHP catches it and raises the same
  fault as the Rust legs.
- `html_entity_decode(…, ENT_HTML5)` leaves `&copy` (no semicolon), `&#128;`, `&#0;` alone, where the HTML
  tokenizer gives `©`, `€`, U+FFFD. So `Html.decodeEntities(s)` is defined as the tokenizer's text decoding and both
  legs use their parser for it (the text of `s` parsed as body text with `<` escaped), never `html_entity_decode`.
- The cloud runner needs `php8.6-xml`/`php8.5-xml` (installed here 2026-12-13; `.claude/cloud-setup.sh` must add them)
  and the test harnesses' `php -n` must add `-d extension=dom` when dom is not built in, as they do for bcmath.

## Risks
- **Two parsers, one tree.** html5ever and lexbor both follow the WHATWG tree-construction algorithm, but a
  divergence in an edge case (foster parenting, `template` contents, a malformed table) would move a preorder index.
  Mitigation: index elements only (text nodes never count); differential cases built from malformed inputs; a
  divergence found is a defect entry, never hidden.
- **The dependency tree.** 42 crates make up their own tree (8 through proc-macro edges; `libc`, `log`, `memchr`, `bitflags`, `hashbrown` and others are already in phorj's), the new-to-phorj count measured when they are added (`markup5ever`, `string_cache`, `phf*`, `tendril`,
  `servo_arc`, `cssparser`, `syn`/`quote` for proc-macros, …) [Verified: `cargo tree` on a scratch crate,
  2026-12-13]. Disclosed in the policy row; `cargo deny`-style advisory checking is still OWED (axis 13).
- **Licence.** `selectors` (and `cssparser`) are MPL-2.0, a file-level copyleft: using them unmodified in a binary is
  allowed; modified MPL files would have to be published. Phorj's other crates are MIT/Apache. Recorded for the
  developer (PENDING below); nothing is modified.
- **PHP floor.** `Dom\HTMLDocument` exists since PHP 8.4, so the 8.5 floor and the 8.6 oracle both have it, but only
  with `dom` loaded: the cloud runner's sury packages ship it shared (`php8.6-xml`), so `php -n` drops it.
- **Deep nesting is quadratic in both parsers.** The WHATWG "p in button scope" scan walks the open-element stack
  at every block start tag, so `<div>` nested N deep costs O(N²) in html5ever and in lexbor alike: 10k / 20k / 40k
  levels take 0.19 / 1.15 / 6.5 s in Rust (release) and 0.07 / 0.31 / 3.6 s in PHP 8.6; nested inline `<b>` is linear
  (40k: 0.016 s vs 0.011 s) [Verified: `var/r9/p18/htmlprobe` `deep` and `deep.php`, 2026-12-13]. Our walk and drop
  are iterative and take milliseconds. A real page is far shallower; the bench (step F) measures real pages.
- **Speed.** A parse per call without the cache would be quadratic over a page's selections; the cache is the
  mitigation and the bench is the check.

## Picks to record PENDING (Invariant 15) when built
Recorded 2026-12-13 as DEC-752, with the `dom` extension tier (UNIFIED-SPEC § The tiers), the four MPL-2.0 crates and the 21 new lock entries (12 for `html5ever`, 9 for `selectors`). Build order: `html5ever` first, `selectors` last.
1. The node type's name `HtmlNode`; elements only (no text-node values).
2. An invalid selector faults (vs a typed error the caller must `try`).
3. Feature `html` in the default build.
4. The MPL-2.0 licence of `selectors`/`cssparser` (a fact the developer may want ruled).

## Decisions Log
- [2026-12-13 11:12] AGREED: DEC-749 (a): HtmlDocument.parse(page).text(), node.attribute(name), node.select(sel) — the developer, closing check-in 2026-12-13.
- [2026-12-13 12:02] ASSUMED (review): the visible-text walk splits words at a WHITESPACE table equal to Unicode White_Space (no-break spaces included), checked by a test against char::is_whitespace — because DEC-747 (a) says whitespace collapsed, no-break spaces included, and expertise-lab's normalise uses Python's str.split, which is White_Space. Alternatives: ASCII whitespace only.
- [2026-12-13 12:02] ASSUMED (review): br is a word boundary in the visible-text walk, beside the HTML Standard's block, list-item and table boxes — because a line break separates words when rendered and expertise-lab's _Text puts a space there. Alternatives: block list only (glues 'a<br>b' into 'ab').
- [2026-12-13 12:02] ASSUMED (review): title text is kept in the visible text (head is not skipped) — because DEC-747 (a) skips only script, style, noscript and template, and expertise-lab's _Text keeps the title. Alternatives: skip head.
- [2026-12-13 12:02] ASSUMED (review): the skip list and the boundary list apply to HTML-namespace elements only: an svg <style> or <title>, or a math element named like a block, is neither skipped nor a boundary; svg and math elements still count in the preorder index (as PHP's getElementsByTagName('*') does, 48-case parity test) and namespaced attribute names keep their prefix (xlink:href) — because the HTML Standard's rendering rules and DEC-747 (a)'s list name HTML elements. Alternatives: match by local name in every namespace.
