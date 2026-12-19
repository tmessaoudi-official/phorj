# LIBRARY-REACHES-MAIN

> (P1; DEC-671 RULED (a) 2026-12-10) **CLOSED 2026-12-19** with measured departures (`docs/plans/DEFECTS-CLOSED.md`).
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** Inside a library package, a bare call or a template tag that names no function of that package and
no import resolves to `package Main`'s same-named function, on every leg.

**Repro.** Directory `LIBRARY-REACHES-MAIN/` (run legs.sh on `src/main.phg`):
```
// src/main.phg                                   package Main; … import Core.List; import Acme.Text;
function mark(List<string> lits, List<string> holes): string { return lits[0] + "(" + holes[0] + ")" + lits[1]; }
function helper(string s): string { return "main-helper:" + s; }
function main(): void { Output.printLine(Text.badge("phorj")); Output.printLine(Text.plain("phorj")); }
// src/Acme/Text/badge.phg                        package Acme.Text;   (no import at all)
function badge(string name): string { return mark"badge {name}!"; }
function plain(string name): string { return helper(name); }
```
check rc=0 ("whole project type-checks clean: 2 files, 2 packages"); VM, `--no-jit`, tree-walker, PHP 8.6 all print
`badge (phorj)!` and `main-helper:phorj`, rc=0.  [Verified: legs.sh, 2026-12-14]

**Expected.** rc=1 at check on every leg, LSP included: `unknown template tag `mark` [E-UNKNOWN-TAG]` at the tag in
`badge.phg` and `unknown identifier`/unknown function for `helper` (`E-UNKNOWN-IDENT`), the diagnostics the same
files get today when `Main` declares neither. Register row DEC-671: "**RULED (a)** — developer, 2026-12-10: 'nothing
in the wind' (2026-07-10) applies to libraries reaching `Main`. The differential test
`a_library_tag_declared_only_in_main_agrees_on_every_leg` is rewritten to expect the refusal."

**Root cause.** `src/loader/resolve.rs`, `fn resolve_value_name` (bare value and tag name) and `fn resolve_call`
(bare call head): after the three resolving arms (a type, "`ctx.defined.get(&(ctx.package.join("."), n.clone()))`",
"`ctx.function_imports.get(&n)`") the final arm is "`} else { n }`": the name is left as written. `Main`'s functions
are keyed bare (`src/loader/mod.rs`, `fn mangle`: "`if package.is_empty() || package == ["Main"] { return name.to_string(); }`"),
so in the merged unit the unresolved bare name IS `Main`'s function and the checker binds it. The loader cannot
refuse there: it does not track locals (`struct ResolveCtx` has no scope), and the same arm is the correct outcome
for a local closure variable.  [Verified: read the three functions and `ResolveCtx`]

**Fix.** Do it in the checker, as DEC-527 did for the method-style call (`src/checker/calls/ufcs.rs`: "DEC-527: the
function table is keyed by the loader-MANGLED name … a bare lookup never found a library package's own function, and
from a library it found `Main`'s instead").
1. The loader hands the checker the set of `Main`'s own function names: every `name` with `("Main", name)` in
   `defined` (Pass 1 of `src/loader/assemble.rs`). Carry it on the loaded unit beside `fn_files`.
   [Inferred: the carrier was not read. Confirm first by: reading what `assemble` returns and how `cli::pipeline`
   hands it to `Checker`; if no carrier fits, add one field.]
2. In the checker, at the three places a bare name falls back to the free-function table, treat the function as NOT
   found when `self.cur_package` is non-empty (library code: `cur_package` is "the prefix before the last `\`",
   empty for `Main`), the name has no `\` and it is in that set:
   - the bare-identifier-as-value lookup in `src/checker/expr/core.rs` (the branch that builds
     "`Ty::Function(param_tys, Box::new(ret_ty), throws)`"), so the existing "`unknown identifier `{name}``"
     `E-UNKNOWN-IDENT` arm is reached;
   - the bare call head (the named-call path in `src/checker/calls/core.rs` that reads `self.funcs` for an
     `Expr::Ident` callee) [Inferred: located by the `normalize_named_args(name, &sig.param_names, …)` caller; the
     exact lookup line was not quoted];
   - the function-mode tag lookup in `src/checker/expr/literals.rs`, so "`unknown template tag `{tag}``"
     `E-UNKNOWN-TAG` is reached.
   A local of that name still wins before these lookups, so a library closure variable named like a `Main` function
   keeps working.
3. Prelude functions are not in the set (they are not in the user's `Main` files), so a prelude's own bare calls and
   a library's use of an injected prelude function are untouched. [Inferred. Confirm first by: a test in which a
   library package member-imports and calls one prelude-provided function.]
4. `E-SHADOW-FN` (`src/checker/plumbing.rs`): a library local named like a `Main` function must not be refused as a
   shadow; apply the same "not found" test there. [Unverified: whether it fires today across packages was not run.]
Invariants: 1 (refused before any leg); 17 (one checker path for `phg check` and the LSP); "nothing in the wind".

**Rejected alternative.** Renaming the unresolved bare name in the loader (to a name nothing defines): the loader
has no scopes, so a library local closure with that name would be renamed too and falsely refused.

**Test first.** `tests/differential.rs`: rewrite `a_library_tag_declared_only_in_main_agrees_on_every_leg` (as the
ruling says) into `a_library_tag_declared_only_in_main_is_refused`: the same `tag_main(true, "")` +
`TAG_LIB_RENDER_FN` project must fail the load/check with `E-UNKNOWN-TAG` on every leg; today the project prints
`MAIN:<x>`. Add `a_library_bare_call_to_a_main_function_is_refused` (the `helper` shape, `E-UNKNOWN-IDENT`) and
`a_library_local_named_like_a_main_function_still_runs`.

**Sabotage check.** Make the set empty in step 1: both refusal tests go red (the program runs).

**Surfaces in the same change.** example: `examples/project/tag-package/README.md` "What is rejected" table gains
the row (a fault is README text); FEATURES.md: n/a; KNOWN_ISSUES.md: delete the entry "LIBRARY-REACHES-MAIN — a
library's bare call or template tag falls back to `Main`'s same-named function with no import (ruled DEC-671: to be
refused)"; transpile: n/a; lift: n/a (a lifted project puts functions in the package that calls them; say so in the
commit after grepping `examples/lift/`); LSP: same diagnostics; editors: n/a; `phg explain`: `E-UNKNOWN-TAG` and
`E-UNKNOWN-IDENT` entries gain "a library does not see `Main`'s functions"; queue row to
`docs/plans/DEFECTS-CLOSED.md`; CHANGELOG.

**Risk and size.** 4 to 5 files, about 40 lines, 3 tests. Could break: any example project whose library calls a
`Main` function bare (the project glob `all_example_projects_match_between_backends` shows it as a check failure;
fix the example by importing or moving the function). Belongs with the plan's "per-package name resolution" family
(M2b); this is its function-name half and stays valid under it, because the refusal lives where the bare lookup is.

**Done when.** legs.sh on the repro project shows rc=1 with `E-UNKNOWN-TAG` on every leg; the three tests pass; the
example projects still pass; the full gate is green.

## Programs (complete, as run)

`LIBRARY-REACHES-MAIN/src/main.phg`

````phorj
package Main;

import Core.Output;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Text;

function mark(List<string> lits, List<string> holes): string {
    return lits[0] + "(" + holes[0] + ")" + lits[1];
}

function helper(string s): string {
    return "main-helper:" + s;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(Text.badge("phorj"));
    Output.printLine(Text.plain("phorj"));
}
````

`LIBRARY-REACHES-MAIN/src/Acme/Text/badge.phg`

````phorj
package Acme.Text;

// No import of anything; `Acme.Text` declares neither `mark` nor `helper`.
function badge(string name): string {
    return mark"badge {name}!";
}

function plain(string name): string {
    return helper(name);
}
````

`LIBRARY-REACHES-MAIN-local/src/main.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Text;

function helper(string s): string { return "main-helper:" + s; }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(helper("m"));
    Output.printLine(Text.viaLocal("phorj"));
    Output.printLine(Text.viaPrelude(3));
}
````

`LIBRARY-REACHES-MAIN-local/src/Acme/Text/local.phg`

````phorj
package Acme.Text;

import Core.Math;

// A local closure named like `Main`'s function, and a use of an imported core function.
function viaLocal(string name): string {
    var helper = function(string s): string { return "local:" + s; };
    return helper(name);
}

function viaPrelude(int n): string {
    return "abs={Math.abs(0 - n)}";
}
````

## Output on 2026-12-14 (release binary, every leg)

`LIBRARY-REACHES-MAIN-local.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
type error at 7:5: `helper` shadows the top-level function `helper`
  [E-SHADOW-FN]
  hint: rename the binding; a local may not share a name with a function (`helper` is callable as a value)
rc=1
=== run (VM, JIT)
type error at 7:5: `helper` shadows the top-level function `helper`
  [E-SHADOW-FN]
  hint: rename the binding; a local may not share a name with a function (`helper` is callable as a value)
rc=1
=== run --no-jit
type error at 7:5: `helper` shadows the top-level function `helper`
  [E-SHADOW-FN]
  hint: rename the binding; a local may not share a name with a function (`helper` is callable as a value)
rc=1
=== run --tree-walker
type error at 7:5: `helper` shadows the top-level function `helper`
  [E-SHADOW-FN]
  hint: rename the binding; a local may not share a name with a function (`helper` is callable as a value)
rc=1
=== transpile
type error at 7:5: `helper` shadows the top-level function `helper`
  [E-SHADOW-FN]
  hint: rename the binding; a local may not share a name with a function (`helper` is callable as a value)
rc=1
=== php 8.6 (transpiled)
(not run: transpile refused the program)
rc=-
````

`LIBRARY-REACHES-MAIN.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK — whole project type-checks clean: 2 files, 2 packages, 5 definitions validated (every file + vendored deps)
rc=0
=== run (VM, JIT)
badge (phorj)!
main-helper:phorj
rc=0
=== run --no-jit
badge (phorj)!
main-helper:phorj
rc=0
=== run --tree-walker
badge (phorj)!
main-helper:phorj
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
badge (phorj)!
main-helper:phorj
rc=0
````
