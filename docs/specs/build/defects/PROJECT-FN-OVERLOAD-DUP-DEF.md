# PROJECT-FN-OVERLOAD-DUP-DEF

> (P1 proposed; DEC-670 RULED (a) 2026-12-10) **CLOSED 2026-12-19**; two spec premises corrected (`docs/plans/DEFECTS-CLOSED.md`).
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** Two same-named free functions in one package of a multi-file project are refused at load with
`E-DUP-DEF` on every leg, whether they sit in one file or two; the same two functions in a single-file program are
an overload set and run.

**Repro.** Same file: directory `PROJECT-FN-OVERLOAD-DUP-DEF/`
(`src/main.phg` + `src/Acme/Text/a.phg`; run legs.sh on `src/main.phg`):
```
// src/main.phg                                  package Main; … import Acme.Text;
function count(int n): string { return "int {n}"; }
function count(string s): string { return "string {s}"; }
function main(): void { Output.printLine(count(3)); Output.printLine(count("x")); Output.printLine(Text.size(3)); }
// src/Acme/Text/a.phg                           package Acme.Text;
function size(int n): string { return "size int {n}"; }
```
Every leg, rc=1: `…/src/main.phg: duplicate definition of `count` in package `Main` (a name must be unique within
its package) [E-DUP-DEF]`.  [Verified: legs.sh, 2026-12-14]
Across files: directory `…/repro/PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/` (`count` split over `src/main.phg` and
`src/count2.phg`, `size` split over `src/Acme/Text/a.phg` and `b.phg`): every leg rc=1,
`…/src/Acme/Text/b.phg: duplicate definition of `size` in package `Acme.Text` … [E-DUP-DEF]`.  [Verified: legs.sh]
Control: with `src/Acme/` removed (one file, so the single-file path), the first program prints `int 3` /
`string x` on every leg.  [Verified: run 2026-12-14, before the second file was added]

**Expected.** First project: `int 3`, `string x`, `size int 3` on every leg. Split project: `int 3`, `string x`,
`size int 3`, `size string x`. Register row DEC-670: "**RULED (a)** — developer, 2026-12-10": "(a) the loader keys
an overload set as one symbol, so a project overloads as a single file does, on every leg (a set may span files of
ONE package only)".

**Root cause.** `src/loader/assemble.rs`, the Pass-1 index loop: "`let table = if is_type { &mut types } else { &mut defined };`"
then "`.insert((pkg.clone(), name.clone()), mangle(&prog.package, name))`" + "`.is_some()`" returns the `E-DUP-DEF`
error for ANY second item with the same `(package, name)`, functions included. The single-file path never runs this
loop, so there the checker's overload collection sees both functions (`E-OVERLOAD-DUPLICATE` in
`src/checker/collect/functions.rs` is its own duplicate rule).  [Verified: read the loop; the control run]

**Fix.**
1. In that loop, when the item is an `Item::Function` and `defined` already holds `(pkg, name)`: do not error if the
   earlier holder is also a function AND both have the same visibility (`prov_fns[(pkg, name)].vis == vis`) AND, when
   that visibility is `private` (file-scoped), both sit in the same file (`prov_fns[..].file == file`). The mangled
   name is identical for every member (`mangle(&prog.package, name)`), so `defined`, and through it `resolve_call`
   and `resolve_value_name` in `src/loader/resolve.rs`, need no change: every call resolves to the one mangled name
   and the checker selects the overload as in a single file.
2. Otherwise (a type and anything, mixed visibilities, a `private` set over two files) keep `E-DUP-DEF`; for the two
   function cases extend the message: "(overloads of one function share one visibility; a `private` overload set
   stays in one file)". No new code.
3. Keep the FIRST member's entries in `prov_fns`, `fn_files` and `item_files` (do not overwrite on the second
   insert) and write that down at the insert: a run-time trace frame of a later overload names the first file, and
   `phg build --php`'s per-item routing emits the whole set (one PHP dispatcher) into the first file.
   [Inferred: `fn_files` and `item_files` are keyed by the mangled name, so they can hold one file per set; the PHP
   sibling emit was not read. Confirm first by: `phg build --php` on the split repro after step 1, and read where
   `item_files` is consumed.]
4. `defs += 1` stays per item (the "N definitions validated" line counts items).
Invariants: 1 (the merged unit is the same list of `FunctionDecl`s a single file would hold; all legs get it);
5 (nothing new reaches a backend); 13 (`src/loader/assemble.rs`: check the size gate).

**Rejected alternative.** Mangling each overload separately in the loader: the checker's overload sets, the VM's
`CallOverload` and the PHP dispatcher are all keyed by the shared name; it would re-implement selection in the loader.

**Test first.** `tests/differential.rs`, new test `a_project_overloads_free_functions_like_a_single_file` next to
`a_library_tag_declared_only_in_main_agrees_on_every_leg`, built with `write_plain_project` from the split repro's
four files and asserted with `project_agrees_php(&entry, "int 3\nstring x\nsize int 3\nsize string x\n", …)`. Today
the load fails with the `E-DUP-DEF` line above. Then in `src/loader/tests/project_structure.rs` (the existing
`E-DUP-DEF` tests): a function and a class of one name still collide; a `private` + public pair still collides; two
`private` overloads in two files still collide.

**Sabotage check.** Drop the "same visibility" condition from step 1: the `private` + public loader test goes red.

**Surfaces in the same change.** example: a new project under `examples/project/` (two packages, a set split over
two files) + its row in `examples/README.md` (the project glob gates it); FEATURES.md: the overloading row says
projects too; KNOWN_ISSUES.md: n/a (no entry; "Method & function overloading (M-RT) — deferred refinements" gets one
line); transpile: covered by the test; lift: n/a; LSP: n/a (`phg check` path); editors: n/a;
`phg explain E-DUP-DEF` (`src/cli/explain/imports_casts.rs`): say when same-named functions are an overload set;
`docs/specs/UNIFIED-SPEC.md` overloading section: one sentence; queue row to `docs/plans/DEFECTS-CLOSED.md`;
CHANGELOG.

**Risk and size.** 1 source file (about 20 lines), 2 test files, 1 example project. Could break: the
`E-DUP-DEF` loader tests (must stay green for types), and step 3's first-file routing on `phg build --php`.

**Done when.** legs.sh on both repro projects prints the expected lines, rc=0, on all legs; the new differential
test and the three loader tests pass; the full gate is green.

## Programs (complete, as run)

`PROJECT-FN-OVERLOAD-DUP-DEF/src/main.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Text;

function count(int n): string { return "int {n}"; }
function count(string s): string { return "string {s}"; }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(count(3));
    Output.printLine(count("x"));
    Output.printLine(Text.size(3));
}
````

`PROJECT-FN-OVERLOAD-DUP-DEF/src/Acme/Text/a.phg`

````phorj
package Acme.Text;

function size(int n): string { return "size int {n}"; }
````

`PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/count2.phg`

````phorj
package Main;

function count(string s): string { return "string {s}"; }
````

`PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/main.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Text;

function count(int n): string { return "int {n}"; }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(count(3));
    Output.printLine(count("x"));
    Output.printLine(Text.size(3));
    Output.printLine(Text.size("x"));
}
````

`PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/a.phg`

````phorj
package Acme.Text;

function size(int n): string { return "size int {n}"; }
````

`PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/b.phg`

````phorj
package Acme.Text;

function size(string s): string { return "size string {s}"; }
````

## Output on 2026-12-14 (release binary, every leg)

`PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/b.phg: duplicate definition of `size` in package `Acme.Text` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== run (VM, JIT)
PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/b.phg: duplicate definition of `size` in package `Acme.Text` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== run --no-jit
PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/b.phg: duplicate definition of `size` in package `Acme.Text` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== run --tree-walker
PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/b.phg: duplicate definition of `size` in package `Acme.Text` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== transpile
PROJECT-FN-OVERLOAD-DUP-DEF-SPLIT/src/Acme/Text/b.phg: duplicate definition of `size` in package `Acme.Text` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== php 8.6 (transpiled)
(not run: transpile refused the program)
rc=-
````

`PROJECT-FN-OVERLOAD-DUP-DEF.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
PROJECT-FN-OVERLOAD-DUP-DEF/src/main.phg: duplicate definition of `count` in package `Main` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== run (VM, JIT)
PROJECT-FN-OVERLOAD-DUP-DEF/src/main.phg: duplicate definition of `count` in package `Main` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== run --no-jit
PROJECT-FN-OVERLOAD-DUP-DEF/src/main.phg: duplicate definition of `count` in package `Main` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== run --tree-walker
PROJECT-FN-OVERLOAD-DUP-DEF/src/main.phg: duplicate definition of `count` in package `Main` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== transpile
PROJECT-FN-OVERLOAD-DUP-DEF/src/main.phg: duplicate definition of `count` in package `Main` (a name must be unique within its package) [E-DUP-DEF]
rc=1
=== php 8.6 (transpiled)
(not run: transpile refused the program)
rc=-
````
