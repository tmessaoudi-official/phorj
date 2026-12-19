# VM-BOUND-CALL-NO-IMPLEMENTOR

> (P1 proposed; no DEC) **CLOSED 2026-12-19** as specified (interface names interned; traits already reached the pool).
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** A call of an interface method whose name no class in the program declares fails the VM's compile
step (`compile error: unknown field `name``, exit 1) although `phg check` is clean and the call is never reached; the
tree-walker and PHP run the program. It is not specific to a bounded type parameter: a plain interface-typed
parameter shows it too.

**Repro.** `VM-BOUND-CALL-NO-IMPLEMENTOR.phg`
```
interface Named { function name(): string; }
class Box<T: Named> {
    constructor(public T v) {}
    function label(): string { return this.v.name(); }
}
function main(): void { Output.printLine("start"); }
```
check rc=0; VM (JIT) `compile error: unknown field `name`` rc=1; `--no-jit` the same, rc=1; tree-walker `start`
rc=0; PHP 8.6 `start` rc=0.  [Verified: legs.sh, 2026-12-14]
Second shape, `…/repro/VM-BOUND-CALL-NO-IMPLEMENTOR-plain.phg`: `function show(Named n): string { return n.name(); }`
with the same interface and no class: check clean, VM `compile error: unknown field `name``, tree-walker `start`.
[Verified: run 2026-12-14]

**Expected.** `start`, rc=0, on every leg (Invariant 2: the tree-walker is the oracle).

**Root cause.** `src/compiler/program.rs`, the name-pool build: "`let mut intern = |name: &str, names: &mut Vec<String>| {`"
is called only inside "`for (ci, c) in class_decls.iter().enumerate() {`" (promoted parameters, fields,
"`ClassMember::Method(f) => intern(&f.name, &mut names),`", hooks, `rename` resolutions). An interface's method names
are never interned. The method-call path then asks for the name's pool index, `src/compiler/cty_members.rs`,
`fn field_name_index`: "`.ok_or_else(|| format!("unknown field `{name}`"))`", whose own comment says "The pool is
pre-built from every declared field name, so a checker-valid read always resolves; an unknown name would be a
compiler bug". With at least one class declaring a method `name` the index exists and the program compiles, which is
why it shows only with no implementor.  [Verified: read both; the two repros differ only in the receiver's static type]

**Fix.**
1. In the same function of `src/compiler/program.rs`, before the first compile that needs the pool (next to the
   class loop), intern every method name of every `Item::Interface` in the program (and of every `Item::Trait`, so a
   trait no class uses cannot hit the same hole: a trait's members reach the pool today only through a using class
   [Inferred: `class_decls` holds classes; not traced for traits]).
2. No run-time change: `Op::CallMethod(idx, argc)` on a receiver whose class lacks the method already faults at
   dispatch; it stays unreachable in a checked program because no value of that interface type can exist.
Invariants: 2 (VM made to match the oracle); 3 (no new `Op`; the `Item` walk added must name every `Item` variant,
no catch-all: use the existing pattern in that file); 6 (the pool is built inside `compile_with`, so every vm-compile
path gets it).

**Rejected alternative.** Making `field_name_index` intern on demand: the pool is shared immutably by nested
compilers ("`names_index: &'a HashMap<String, usize>`" in `src/compiler/ctors.rs` and the lambda compiler), so
interning late would need a mutable pool through every one of them for one missing loop.

**Test first.** `tests/differential.rs`, new test `an_interface_method_nobody_implements_still_compiles` beside
`a_bound_on_a_generic_method_or_class_is_checked_where_it_binds`, `agree_out_php` on both repro programs with
expected `start\n`. Today the VM leg fails with `compile error: unknown field `name``.

**Sabotage check.** Skip the interface loop for interfaces with zero implementors: the test goes red.

**Surfaces in the same change.** example: n/a (no new feature; the two programs are test fixtures); FEATURES.md: n/a;
KNOWN_ISSUES.md: n/a (no entry); transpile, lift, LSP, editors, `phg explain`: n/a; queue row to
`docs/plans/DEFECTS-CLOSED.md` (correct its title: not bound-specific); CHANGELOG.

**Risk and size.** 1 file, about 10 lines, 1 test. The pool grows by the interface method names: pool indices of
existing names may shift, so any test that pins a disassembly listing (`phg disassemble` goldens) may need
regenerating; `src/compiler/program.rs` is near the size cap (check `scripts/size-gate.sh` after `cargo fmt`).

**Done when.** legs.sh on both repros prints `start` rc=0 on all legs; the new test passes; the full gate is green.

## Programs (complete, as run)

`VM-BOUND-CALL-NO-IMPLEMENTOR-plain.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

interface Named { function name(): string; }

function show(Named n): string { return n.name(); }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("start");
}
````

`VM-BOUND-CALL-NO-IMPLEMENTOR-trait.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

trait Greets {
    function hello(): string { return this.who() + "!"; }
    function who(): string { return "trait"; }
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("start");
}
````

`VM-BOUND-CALL-NO-IMPLEMENTOR.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

interface Named { function name(): string; }

class Box<T: Named> {
    constructor(public T v) {}
    function label(): string { return this.v.name(); }
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("start");
}
````

## Output on 2026-12-14 (release binary, every leg)

`VM-BOUND-CALL-NO-IMPLEMENTOR-trait.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
start
rc=0
=== run --no-jit
start
rc=0
=== run --tree-walker
start
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
start
rc=0
````

`VM-BOUND-CALL-NO-IMPLEMENTOR.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
compile error: unknown field `name`
rc=1
=== run --no-jit
compile error: unknown field `name`
rc=1
=== run --tree-walker
start
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
start
rc=0
````
