# HTML-OVERLOAD-NEVER-SELECTED

> (CLOSED 2026-12-19 by a point fix, not the static-resolution design below: `Html`/`Attr` dispatch as strings,
> sound because `E-OVERLOAD-ERASE` refuses every set where a raw string could reach them. Acceptance 1 to 3 hold;
> 4 is met by the dispatcher's `is_string`, not a direct call; 5's comments are rewritten. Ledger:
> `docs/plans/DEFECTS-CLOSED.md`. DEC-219's static resolution stays a deferred optimisation.)
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Reproduces.** `HTML-OVERLOAD-NEVER-SELECTED.phg`:
```
function page(Html h): string { return "html:" + Html.render(h); }
function page(int n): string { return "int:{n}"; }
function main(): void { Output.printLine(page(7)); Output.printLine(page(html"<b>x</b>")); }
```
check rc=0; VM, `--no-jit`, tree-walker: `int:7`, then `runtime error at 14: no overload of `page` matches the
argument types`, rc=1; PHP 8.6: `int:7`, then `Fatal error: Uncaught LogicException: no matching overload for
page`, rc=255.  [Verified: legs.sh, 2026-12-14]

**Why it is a family row.** The dispatcher chooses by the run-time value, and an `Html` is a plain string at run
time: `src/dispatch.rs` keeps `Html`/`Attr` parameters unmatched on purpose ("`Html` and `Attr` stay `Named`: at run
time they are strings, so a string kind would let a raw string reach an `Html` parameter" and
"HTML-OVERLOAD-NEVER-SELECTED keeps them unselected until they get a tag").  [Verified: read] The queue row's own
fix, "a runtime tag for `Html` and `Attr` on every leg", changes the value representation on three legs (and PHP
would need a wrapper object where it has a string today). Under static overload resolution the checker already
knows the argument is `Html` and binds the overload at compile time; no tag is needed and the point fix would be
thrown away. DEC-219 (register): "**RULED: static overload resolution** — the checker picks the overload at compile
time when argument types are statically known (zero-cost direct call); runtime multiple-dispatch remains ONLY for
genuinely union-typed args", with "Deferred (low priority…)" and the soundness note that the sound subset is
"primitive/leaf arg types". `Html` and `Attr` are leaf types (nothing extends them), so they sit inside that subset.
What is still unruled for the family is the non-leaf part (a static `Animal` holding a `Dog`): DEC-705, see
`RULINGS.md`.

**What this row adds to the family's acceptance tests.**
1. The program above prints `int:7`, `html:<b>x</b>` on every leg.
2. `f((int, string) t)` + `f(Html? h)` called with `(1, "t")`, with `null` and with `html"<b>x</b>"` selects without
   an "ambiguous" fault (the second half of the queue row; not re-run today [Unverified: taken from the row]).
3. A raw `string` argument never reaches an `Html` overload: `page(string)` + `page(Html)` is still
   `E-OVERLOAD-ERASE`, and `page(Html)` + `page(int)` called with `"<b>x</b>"` is a check error, not a selection.
4. The PHP leg calls the selected overload directly (no dispatcher test on a string it cannot tell apart).
5. `src/dispatch.rs`: the two comments quoted above are removed with the special case.

## Programs (complete, as run)

`HTML-OVERLOAD-NEVER-SELECTED-tuple.phg`

````phorj
package Main;

import Core.Output;
import Core.Html;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

function f((int, string) t): string { return "tuple"; }
function f(Html? h): string { return "html-or-null"; }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(f((1, "t")));
    Output.printLine(f(null));
    Output.printLine(f(html"<b>x</b>"));
}
````

`HTML-OVERLOAD-NEVER-SELECTED.phg`

````phorj
package Main;

import Core.Output;
import Core.Html;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

function page(Html h): string { return "html:" + Html.render(h); }
function page(int n): string { return "int:{n}"; }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(page(7));
    Output.printLine(page(html"<b>x</b>"));
}
````

## Output on 2026-12-14 (release binary, every leg)

`HTML-OVERLOAD-NEVER-SELECTED-tuple.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
runtime error at 13: ambiguous overloaded call to `f`
    Output.printLine(f((1, "t")));
stack trace (most recent call first):
  → main               line 13
rc=1
=== run --no-jit
runtime error at 13: ambiguous overloaded call to `f`
    Output.printLine(f((1, "t")));
stack trace (most recent call first):
  → main               line 13
rc=1
=== run --tree-walker
runtime error at 13: ambiguous overloaded call to `f`
    Output.printLine(f((1, "t")));
stack trace (most recent call first):
  → main               line 13
rc=1
=== transpile
rc=0
=== php 8.6 (transpiled)

Fatal error: Uncaught LogicException: ambiguous overloaded call to f in /tmp/tmp.ZCcIdCLs10/out.php:12
Stack trace:
#0 /tmp/tmp.ZCcIdCLs10/out.php(16): f(Array)
#1 /tmp/tmp.ZCcIdCLs10/out.php(20): main()
#2 {main}
  thrown in /tmp/tmp.ZCcIdCLs10/out.php on line 12
rc=255
````

`HTML-OVERLOAD-NEVER-SELECTED.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)
int:7

Fatal error: Uncaught LogicException: no matching overload for page in /tmp/p85/o.php:13
Stack trace:
#0 /tmp/p85/o.php(17): page('<b>x</b>')
#1 /tmp/p85/o.php(19): main()
#2 {main}
  thrown in /tmp/p85/o.php on line 13
rc=255
````

`HTML-OVERLOAD-NEVER-SELECTED.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
int:7
runtime error at 14: no overload of `page` matches the argument types
    Output.printLine(page(html"<b>x</b>"));
stack trace (most recent call first):
  → main               line 14
rc=1
=== run --no-jit
int:7
runtime error at 14: no overload of `page` matches the argument types
    Output.printLine(page(html"<b>x</b>"));
stack trace (most recent call first):
  → main               line 14
rc=1
=== run --tree-walker
int:7
runtime error at 14: no overload of `page` matches the argument types
    Output.printLine(page(html"<b>x</b>"));
stack trace (most recent call first):
  → main               line 14
rc=1
=== transpile
rc=0
=== php 8.6 (transpiled)
int:7

Fatal error: Uncaught LogicException: no matching overload for page in /tmp/tmp.XKH4HyGg2F/out.php:13
Stack trace:
#0 /tmp/tmp.XKH4HyGg2F/out.php(17): page('<b>x</b>')
#1 /tmp/tmp.XKH4HyGg2F/out.php(19): main()
#2 {main}
  thrown in /tmp/tmp.XKH4HyGg2F/out.php on line 13
rc=255
````
