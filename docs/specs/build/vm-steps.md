# Fused steps, answers in place, and kernels that look at eight bytes

> Build spec, written 2026-12-31 after the work, steps 2 to 5 of the no-loss plan (`docs/plans/2026-12-30-no-loss.plan.md`): `jsonround`, `jsonopts`,
> `queryparse`, `spaceshipsort`, `fslines`, `fsforeachline`, `listcontains`, `mapunion`, `trimascii` and the repeated-text twins. The value it
> stands on is `json-values.md`. Nothing a program can see changes, so no ruling is needed; the cost that is the developer's to accept is in section 7.

## 1. Why not native code for every value

The plan said: let the JIT compile functions over values of any type. Before building it, its ceiling was measured: `jsonround` with the dispatch of bytecode taken out by hand only
reached the time of PHP. The time was in what the ops do (copies of 32 bytes, calls for one field, objects made and never read), and native code would call the same helpers.
So the helpers and the ops around them were changed, and the native tier stays as it is: ints, floats, short texts, flat lists.

## 2. Steps (`src/vm/steps`)

`Vm::run_steps(&mut frame, floor)` runs the common ops itself, in one function with the frame in local variables. Any other op is left to `exec_op`, the
one place that knows every op, and the loop goes on behind it.

- **A row of ops that always come together is one `Step`**: a local and a constant compared and jumped on, a field of a local, `list[i]`, a map entry with a constant key, a call whose
  arguments are locals. `Steps` is worked out once per function, at its first run (`Chunk.steps`), next to the code, which stays as it is: `disassemble`, the validator, the debugger and the JIT read the ops.
- **A step does all of its row or nothing.** When it cannot (another type, an overflow, a key that is not there), it changes nothing and the ops run one by one, so every fault has the message and the line it always had.
- **Every op has its own entry**, so a jump into the middle of a row begins there.

## 3. Answers in place (`steps/glance`)

A function that only looks (at most 64 parts; jumps ahead only; reads of its arguments, fields, payloads and map entries; comparisons, sums, `match`) and gives one value is answered from where its arguments lie, without a
frame and without counting a reference: comparators, getters, small callbacks. `Glance::of` reads the bytecode into `Part`s once; a function with anything else has none.
- It gives up without a trace, and then the function is called: on an overflow, a division by zero, an unset field, a type it does not know. It can, because nothing it does has an effect: the one write, `this.f = v` as the last op, comes after all checks.
- A function marked `#[UncheckedOverflow]` has none, since its sums wrap.
- One that gave up 1,000 times is only called from then on.
- The depth of calls is checked first, so an endless recursion ends where it did.
- `Record`: a constructor that only stores its arguments, and a map literal with constant keys, are made in place in the same way.

## 4. Values where they stay (`value/place.rs`)

A value that is written in parts and then moved as a whole makes the processor wait for the parts. `fill`, `copy`, `give` and `shift` write each kind of value directly where it stays.

## 5. Kernels

The release build optimizes the program as one piece, and may then call a small function or closure it used to write into the loop. In a loop that runs for each element, write a plain `for` and mark the small functions it uses `#[inline(always)]`; compare every bench with the engine from before, since the gate only sees losses against PHP.

| What | How | Where |
|---|---|---|
| search a byte, find what JSON escapes, tell ASCII | eight bytes at once, in safe Rust | `src/scan.rs` |
| compare short texts and map keys | up to three words | `phstr/bytes.rs`, `jit/handles/{small_maps,map_lookup}.rs` |
| `String.contains`, `trimAscii`, `List.contains` in native code | two bytes of the needle in 16 places at once; the whole slot; four elements per turn | `jit/handles/text_{search,trim}.rs`, `jit/emit_unboxed/list_contains.rs` |
| a list that grows | a block up to 512 bytes is moved by hand: the allocator's own `realloc` takes its slow way for those (about 900 instructions against 120) | `value/alloc.rs` |
| lines of a file | the buffer is known to be ASCII or checked once; a line that nobody kept is written over by the next | `native/fs_lines.rs`, `PhStr::refill` |
| `x = Native(x, …)` | the place is emptied first, so the native has the only reference | `NativeEval::Update`, `vm/reuse.rs`, `interpreter/reuse.rs` |
| the literal `-1` | one constant and no longer two ops | `compiler/expr/core.rs` |

## 6. Parts of a request that are made when they are read

PHP frameworks parse every parameter, and so did we. `Request.parse` now checks all limits, keeps the head's text once, and makes a field (`query`, `headers`, `cookies`, `path`, …) when the program first reads it
(`Fields::Later`). `query.get("a")` searches the text; `query.all()` makes the map, once.

- A program cannot tell: a field depends on the head only, which never changes. The one fault it can end in is a lack of memory.
- What changes (`attributes`) is made before an object is copied (`req with {…}`), so both objects share it as before.
- A text over 1,024 bytes is never searched: the map is made at the first question. Whoever sends a request picks its length, and must not pick the cost of each question.
- `bench/micro/queryall` reads every value and header, as its PHP twin does. Without it the gain would have hidden a loss: 0.89 of PHP at the first measurement of 2026-12-31, 1.15 to 1.33 since the objects are used again.
- The objects of a small request (up to 4,096 bytes, no body) serve the next one of the thread, once the program has let go of them. Every field is cleared first. A request whose `attributes` or `body` the program read is freed instead: something may have been put into those.

## 7. The release build

`[profile.release]` gets `lto = "fat"` and `codegen-units = 1`: 1.10 to 1.17 times faster on `jsonround`, `queryparse` and `dbwork`, for a build of 5 to 7 minutes instead of 2. Tests and the everyday `dev` build do not change.
Profile-guided builds were measured and rejected: they made `mapunion`, `trimascii` and `mapkeys` slower.

## 8. What proves it

- `tests/vm_steps.rs`: programs for each step, answer and kernel on the VM with and without native code, the tree-walker and PHP, with the output of the engine before this work; 25 programs that end in a fault, with message, trace and exit code.
- `tests/json_values.rs`: 4,004 documents cut off or with a byte changed (3,757 of them refused), each read or refused as by the engine before; the test holds a checksum of all the answers.
- `src/vm/steps/tests/`: 300 programs made at random (more with `PHORJ_STEPS_GEN_N`), each run with the steps, op by op, with native code and on the tree-walker; text, message and trace must be the same (the tree-walker's: text and message). The test fails when a
  kind of step is never made. It stands here because of a defect that all other tests and four reviews passed: `LengthOf` took the first of several locals before the call instead of the last, so
  `"{a}{b}{String.length(c)}"` printed the wrong text. The generator finds that one by itself.
- Deliberate breaks, one per part, each turning a test red.
- Unit tests beside the kernels: every length, every place in a word.

## 9. Ties

`floatloop` and `floatmul` are level with PHP and stay there. A turn of `floatloop` takes 0.934 ns, measured from 2.5 to 10 million turns, plus 1.3 µs for all: that is the four cycles that one addition takes before
the next can use its result. `floatmul` is a multiplication and an addition, eight cycles. Any order of the instructions around them fits into that time, and adding in another order would give another result.
