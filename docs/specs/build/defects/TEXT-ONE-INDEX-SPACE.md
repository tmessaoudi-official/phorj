# TEXT-ONE-INDEX-SPACE

> (P1 proposed; DEC-677 RULED (a) 2026-12-10, supersedes DEC-616 and DEC-256's 2026-07-17 amendment) **CLOSED 2026-12-20** with measured departures (`docs/plans/DEFECTS-CLOSED.md`); the residue is PENDING as DEC-775.
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** `String.length`, `indexOf`, `lastIndexOf` and `substring` all count BYTES on every leg, and
`substring` faults when a byte range ends inside a character, so ordinary non-English text crashes a program. (The
codepoint `substring` that DEC-616 ruled was never built: the register says "never built", and the binary agrees.)

**Repro.** `TEXT-ONE-INDEX-SPACE.phg`
```
string s = "café:latte";
Output.printLine("length={String.length(s)}");
Output.printLine("indexOf={String.indexOf(s, \":\") ?? -1}");
Output.printLine("lastIndexOf={String.lastIndexOf(s, \"t\") ?? -1}");
Output.printLine("after={String.substring(s, (String.indexOf(s, \":\") ?? -1) + 1, String.length(s))}");
Output.printLine("head={String.substring(s, 0, 4)}");
```
check rc=0. VM, `--no-jit`, tree-walker: `length=11`, `indexOf=5`, `lastIndexOf=9`, `after=latte`, then
`runtime error at 15: String.substring split a multibyte character (byte-indexed)`, rc=1. PHP 8.6: the same four
lines, then `Fatal error: Uncaught UnexpectedValueException: String.substring split a multibyte character
(byte-indexed)`, rc=255.  [Verified: legs.sh, 2026-12-14]

**Expected.** `length=10`, `indexOf=4`, `lastIndexOf=8`, `after=latte`, `head=café`, rc=0, on every leg. Register
row DEC-677: "(a) one index space, codepoints: `length`, `indexOf`, `lastIndexOf`, `substring` and `charAt` count
codepoints, bytes through `Bytes` / a byte-length accessor (DEC-256 as first ruled), the PHP leg through the PCRE
`/u` helpers (no mbstring)" — "**RULED (a)** — developer, 2026-12-10 (`AskUserQuestion`): supersedes DEC-616, and
DEC-256's 2026-07-17 amendment that kept `length` in bytes. Pre-1.0, changed outright (DEC-416): examples, lifter
and PHP twins in the same change."

**Root cause.** The natives are byte-based by construction:
- `src/native/text.rs`, `fn text_len`: "`[Value::Str(s)] => Ok(Value::Int(s.len() as i64)),`"; PHP twin in
  `src/native/text_registry.rs`: "`php: |a| format!("strlen({})", parg(a, 0)),`".
- `fn text_index_of`: "`.find(needle.as_str())`" (a byte offset); twin `__phorj_text_index_of` = `strpos` → null
  (`src/transpile/runtime_php.rs`, gate `uses_text_index_of`).
- `fn text_last_index_of`: "`.rfind(needle.as_str())`"; twin: an inline arrow function over `strrpos`.
- `src/native/text_substring.rs`, `fn text_substring`: "`let bytes = s.as_bytes();`" … "`String::from_utf8(bytes[begin as usize..end as usize].to_vec())`"
  with the fault text; twin `__phorj_substring` = `substr` + a `preg_match('//u', …)` validity check (DEC-560).
[Verified: read all four natives and both helper bodies in the transpiled output]

**The complete list.** [Verified: `grep -n 'name: "' src/native/text_registry.rs`, 46 `Core.String` natives; each
row below probed on the binary or read]

| Native | Today | After | Native-leg change | PHP twin after |
|---|---|---|---|---|
| `String.length(s): int` | bytes (`café` → 5) | codepoints (4) | `s.chars().count()`; ASCII fast path `if s.is_ascii() { s.len() }` | `preg_match_all('/./us', $s)` (the twin `codepointLength` has today) |
| `String.indexOf(s, n): int?` | byte offset | codepoint offset | `s.find(n).map(\|i\| s[..i].chars().count())` | helper below |
| `String.lastIndexOf(s, n): int?` | byte offset | codepoint offset | `s.rfind(n).map(\|i\| s[..i].chars().count())` | helper below |
| `String.substring(s, start, length): string` | byte start / byte length, PHP `substr` clamping, mid-character fault | codepoint start / codepoint length, the same clamping rules (negative start and negative length count from the end, out of range clamps to empty, a huge length means "to the end"), no fault possible | collect `char_indices`, apply today's `begin`/`end` arithmetic to the codepoint count `n`, slice at the two byte offsets | helper below |
| `String.charAt` | does not exist (`grep -rn charAt src` has no hit) | not built here | — | see DEC-775 (the register) |
| `String.codepointLength(s)` | codepoints | unchanged; now equal to `length` | none | none (keep: removing a native is a separate decision) |
| `String.characters`, `chunk`, `reverse`, `codepoints` | already per codepoint (`chunk("cafés", 4)` → `café`, `s`) | unchanged | none | none |
| `String.padLeft` / `padRight(s, width, pad)` | width in BYTES (`padLeft("café", 6, ".")` → `.café`) | NOT ruled | none in this change | residue |
| `Regex` match `start()` / `startOf(n)` | byte offsets (stated in `examples/guide/regex-captures.phg`) | NOT ruled | none in this change | residue |
| `Bytes.length`, `Bytes.find`, `Bytes.slice` | bytes | unchanged: the byte accessors DEC-677 names | none | none |
| `removePrefix`/`removeSuffix` (twins use `strlen` internally), `count`, `split`, `splitOnce`, `replace`, `contains`, `startsWith`, `endsWith`, `trim*`, `repeat`, `join`, `lines`, case functions | no index or width in the signature | unchanged | none | none |

PHP helpers (PCRE `/u`, no mbstring, no ini extension), exact text, run on PHP 8.6 in the image with the outputs
shown (`php/text-twins.php`: `10 4 8 NULL`, then
`latte|café|la|fé||caf|latte||`, then `0 0 1 []`)  [Verified: `scripts/dk php -n`, 2026-12-14; the 8.5 floor was not
run: the `phorj-dev:php8.5` image is absent on this machine and was mid-build; the functions used exist since PHP 7]:
```php
function __phorj_text_index_of($s, $needle) {
    $i = strpos($s, $needle);
    return $i === false ? null : preg_match_all('/./us', substr($s, 0, $i));
}
function __phorj_text_last_index_of($s, $needle) {
    $i = strrpos($s, $needle);
    return $i === false ? null : preg_match_all('/./us', substr($s, 0, $i));
}
function __phorj_substring($s, $start, $length) {
    return implode('', array_slice(preg_split('//u', $s, -1, PREG_SPLIT_NO_EMPTY), $start, $length));
}
```
`array_slice` has `substr`'s start/length conventions, which is why the clamping cases above agree with the Rust
arithmetic in `fn text_substring`. `length` needs no helper: emit `preg_match_all('/./us', X)`.

**Fix.**
1. Native legs: the four changes in the table (`src/native/text.rs`, `src/native/text_substring.rs`). Remove the
   fault "String.substring split a multibyte character (byte-indexed)" and its `map_err`. Faults stay single-sourced
   in the native (Invariant 4: no kernel in a backend).
2. JIT: `src/jit/analyze/natives.rs` recognises `Core.String.length` for inlining ("Is native-registry entry `id`
   the `Core.String.length` native (the sole `CallNative` in the P-2a…"). The inlined form reads a byte length
   [Inferred: from the SSO design notes; the emitter was not read]. Either the inline counts codepoints (ASCII fast
   path on the SSO bytes, call-out otherwise) or the analyser stops inlining it. Confirm first by reading that
   emitter; the differential test below must run a hot loop with the JIT on and `PHORJ_JIT_EXPLAIN=1` showing the
   function compiled, on a non-ASCII string.
3. PHP twins: the registry entries in `src/native/text_registry.rs` (`length`, `indexOf`, `lastIndexOf`) and
   `fn php_substring`; the helper bodies in `src/transpile/runtime_php.rs`; a new gate `uses_text_last_index_of`
   beside `uses_text_index_of` (`src/transpile/gates.rs`, `src/transpile/native_gates.rs`) and its row in
   `src/transpile/helper_buckets/registry.rs` ("`("__phorj_text_index_of", 1),`"). The memory note for this repo says a
   new helper has four registry spots: follow `__phorj_text_index_of` through all of them.
   `lastIndexOf`'s arguments are each named once and in order in the new helper call, so `native_order.rs` needs
   nothing.
4. Lifter (`lift_from`): `String.length` loses `"strlen"` and `String.substring` loses `"substr"` (PHP's are byte
   functions; mapping them to codepoint natives would change a lifted program on non-ASCII text silently). Add
   `"mb_strlen"` to `length`, `"mb_strpos"` to `indexOf`, `"mb_strrpos"` to `lastIndexOf`, `"mb_substr"` to
   `substring` ONLY for the call shapes whose semantics match (two or three arguments, no encoding argument, no
   offset argument). What `strlen` / `substr` / `strpos` lift to instead is a choice: DEC-775 (the register),
   question (1). Until it is answered the build removes the two `lift_from` entries and the
   `("substr", [s, i])` arm of `src/lift/lifter/arity_fns.rs`, so those calls fall to the lifter's loud
   unmapped-builtin path. [Inferred: that an unmapped builtin is reported loudly, from `unmapped_builtins.rs`
   existing; not run.] `examples/lift/arity.phg` (holds `s.substring(i, 9223372036854775807)`) and its PHP source
   change with it.
5. Prelude code written in Phorj inside the binary uses these natives and must keep its meaning:
   `src/cli/preludes.rs` ("`String.substring(s, 0, String.length(s) - 1)`", dropping a trailing `Z`) and
   `src/cli/http_prelude.rs` ("`return String.substring(seg, 1, -1);`"): both are index-space-consistent and stay
   correct in codepoints. Grep every prelude and `src/ext/` Phorj source for `String.length` used as a BYTE count
   (a `Content-Length`, a buffer size) and switch those to `Bytes.length(Bytes.fromString(s))`.
   [Verified: the two quoted uses; the wider grep covered `src/cli` only]
6. `DEC-560`'s test half for substring: `tests/differential.rs`,
   `dec560_remainder_product_and_substring_faults_also_fault_on_php` — its substring case now returns a value;
   move it to the new test.
Invariants: 1 (same value on three legs; expected output stated in the test); 4; 14 (PHP twins are faithful, no
refusal needed); 16 (helpers are the accepted tool, disclosed here); 17 (lift in the same change, step 4); 18
(bench: below).

**Rejected alternative.** Bytes everywhere with the fault kept (DEC-677 option (b)) and codepoint `substring` over
byte `length` (DEC-616): both ruled out by DEC-677. Building `String.charAt` in the same change: it is a new native
whose out-of-range behaviour no row has ruled.

**Test first.** `tests/differential.rs`, new test `text_indices_count_codepoints_on_every_leg`, `agree_out_php` on
the repro with the expected block above plus the clamping cases of the PHP probe (`(-5, 2)`, `(2, -6)`, `(99, 1)`,
`(-99, 3)`, `(5, 9223372036854775807)`, `(3, -9)`, the empty string, an empty needle) and one 4-byte character
(`"a😀b"`: length 3). Today the repro stops at the substring fault after printing `length=11`. Unit tests:
`src/native/text_tests.rs`, `text_last_index_of_matches_strrpos` (its expectations are byte offsets "captured from
real `php -n` 8.5 (strrpos)": re-derive for codepoints; the ASCII rows do not change) and
`text_breadth_pad_indexof_substring`.

**Sabotage check.** Change the `length` twin back to `strlen(…)`: the PHP leg prints `length=11` and the test is red
on the PHP comparison only (which proves the test compares the PHP leg).

**Surfaces in the same change.**
- examples: 17 files under `examples/` call the four changed natives by their qualified name (19 with the two files that only call `padLeft`/`padRight`, listed too) (`String.length` 18 calls in 15
  files, `String.substring` 4 in 3, `String.indexOf` 2 in 1, `String.lastIndexOf` 1 in 1; plus one method-style
  `.substring(` in `examples/lift/arity.phg`): `fs/foreach-line`, `guide/debug-dump`, `guide/default-params`,
  `guide/file`, `guide/map-number-keys`, `guide/result-combinators`, `guide/secret`, `guide/string-accumulate`,
  `guide/string-spans`, `guide/strings-ext`, `guide/sum-by`, `guide/text-ops`, `guide/text`, `guide/trim-ascii`,
  `guide/unicode-codepoints`, `guide/unicode-native`, `guide/union-collections`, `lift/arity`,
  `web/response-capture`.  [Verified: scripted count, 2026-12-14; method-style `s.length()` calls on strings are
  NOT in the count: `.length(` appears 93 times in example `.phg` files and most receivers are lists.] Only a call
  on non-ASCII text changes output; the differential will name each (expected-output files and README blocks).
  `guide/unicode-codepoints.phg`, `guide/unicode-native.phg`, `guide/string-spans.phg` and
  `guide/regex-captures.phg` DESCRIBE the byte rule in comments ("`start()` / `startOf(n)` are BYTE offsets — the
  unit `String.substring` and `String.length` use"): rewrite the text. New example: `guide/text-indices.phg` (the
  repro) + README row.
- `bench/`: 17 `String.length(` calls in 12 files; `playground/examples.js` mirrors (15 `String.length`, 4
  `String.substring`, 2 `String.indexOf`, 1 `String.lastIndexOf`): regenerate.
- FEATURES.md (the string rows, and the "Unicode string tier" row that sells `codepointLength` as the codepoint
  count); KNOWN_ISSUES.md: n/a (no entry under this id; grep "byte-indexed" for stale text); transpile: step 3;
  lift: step 4; LSP: hover text of the four natives (it prints the registry doc comments: update them); editors:
  n/a; `phg explain`: any entry quoting the substring fault; `docs/specs/UNIFIED-SPEC.md` string section;
  register: DEC-616 already marked superseded; queue row to `docs/plans/DEFECTS-CLOSED.md`; CHANGELOG (behaviour
  change, called out).

**Risk and size.** About 15 source files and the example/bench/playground text, about 250 lines of code. Risks, in
order: (1) the JIT inline of `String.length` (step 2): a miss is a silent VM-JIT-only divergence on non-ASCII text;
(2) speed: `length` goes from O(1) to O(n) on non-ASCII strings on every leg, and `substring` / `indexOf` add a
pass. Axis 1 is armed (`scripts/microbench-gate.sh`): run `phg benchmark` before/after on the 12 bench files that
call `String.length` (Invariant 11); the ASCII fast path is what keeps the ASCII benches flat [Inferred: not
measured]. The PHP twin of `length` also gets slower (`preg_match_all` vs `strlen`), which helps the ratio but is
not the point. (3) Prelude or extension code that used `String.length` as a byte count (step 5).
Guarded by: `all_examples_match_between_backends`, the microbench gate, `tests/lift_roundtrip.rs`.

**Done when.** legs.sh on the repro prints the five expected lines, rc=0, on all legs (JIT on and off); the new
test passes; `phg benchmark` before/after numbers for the string benches are in the commit; the lift of a PHP file
using `mb_strlen` / `mb_substr` round-trips and one using `strlen` is reported loudly (or lifts per the residue
ruling); the full gate is green.


## FAMILY entries

## Programs (complete, as run)

`TEXT-ONE-INDEX-SPACE-lift.php`

````php
<?php
$s = "abc";
echo strrev($s), "\n";
echo mb_strlen($s), "\n";
````

`TEXT-ONE-INDEX-SPACE-others.phg`

````phorj
package Main;

import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string s = "café";
    Output.printLine("codepointLength={String.codepointLength(s)}");
    Output.printLine("padLeft=[{String.padLeft(s, 6, \".\")}]");
    Output.printLine("padRight=[{String.padRight(s, 6, \".\")}]");
    Output.printLine("characters={String.join(String.characters(s), \"|\")}");
    Output.printLine("reverse={String.reverse(\"abc\")}");
    Output.printLine("chunk={String.join(String.chunk(\"cafés\", 4), \"|\")}");
    Output.printLine("count={String.count(\"éé\", \"é\")}");
}
````

`TEXT-ONE-INDEX-SPACE.phg`

````phorj
package Main;

import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string s = "café:latte";
    Output.printLine("length={String.length(s)}");
    Output.printLine("indexOf={String.indexOf(s, \":\") ?? -1}");
    Output.printLine("lastIndexOf={String.lastIndexOf(s, \"t\") ?? -1}");
    Output.printLine("after={String.substring(s, (String.indexOf(s, \":\") ?? -1) + 1, String.length(s))}");
    Output.printLine("head={String.substring(s, 0, 4)}");
}
````

## Output on 2026-12-14 (release binary, every leg)

`TEXT-ONE-INDEX-SPACE.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)
length=11
indexOf=5
lastIndexOf=9
after=latte

Fatal error: Uncaught UnexpectedValueException: String.substring split a multibyte character (byte-indexed) in /tmp/p85/o.php:34
Stack trace:
#0 /tmp/p85/o.php(9): __phorj_substring('caf\xC3\xA9:latte', 0, 4)
#1 /tmp/p85/o.php(11): main()
#2 {main}
  thrown in /tmp/p85/o.php on line 34
rc=255
````

`TEXT-ONE-INDEX-SPACE.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
length=11
indexOf=5
lastIndexOf=9
after=latte
runtime error at 15: String.substring split a multibyte character (byte-indexed)
    Output.printLine("head={String.substring(s, 0, 4)}");
stack trace (most recent call first):
  → main               line 15
rc=1
=== run --no-jit
length=11
indexOf=5
lastIndexOf=9
after=latte
runtime error at 15: String.substring split a multibyte character (byte-indexed)
    Output.printLine("head={String.substring(s, 0, 4)}");
stack trace (most recent call first):
  → main               line 15
rc=1
=== run --tree-walker
length=11
indexOf=5
lastIndexOf=9
after=latte
runtime error at 15: String.substring split a multibyte character (byte-indexed)
    Output.printLine("head={String.substring(s, 0, 4)}");
stack trace (most recent call first):
  → main               line 15
rc=1
=== transpile
rc=0
=== php 8.6 (transpiled)
length=11
indexOf=5
lastIndexOf=9
after=latte

Fatal error: Uncaught UnexpectedValueException: String.substring split a multibyte character (byte-indexed) in /tmp/tmp.rWSXp426Bn/out.php:34
Stack trace:
#0 /tmp/tmp.rWSXp426Bn/out.php(9): __phorj_substring('caf\xC3\xA9:latte', 0, 4)
#1 /tmp/tmp.rWSXp426Bn/out.php(11): main()
#2 {main}
  thrown in /tmp/tmp.rWSXp426Bn/out.php on line 34
rc=255
````
