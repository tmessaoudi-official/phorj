# Pseudo-random numbers (`Core.Random`)

A **seeded** pseudo-random generator. The same seed always replays the same stream, so a program is
reproducible — handy for tests, simulations, and shuffles you want to repeat.

```phorj
import Core.Random;

Random.seed(n: int) -> void                  // reset the generator to a deterministic state
Random.nextInt() -> int                      // advance; return the raw non-negative value
Random.nextFloat() -> float                  // advance; return a dyadic value in [0.0, 1.0)
Random.intBetween(lo: int, hi: int) -> int   // advance; return a value in [lo, hi] (inclusive)
```

Run [`dice.phg`](dice.phg):

```console
$ phg run examples/random/dice.phg
Five d6 rolls:
  roll 0: 1
  roll 1: 6
  roll 2: 4
  roll 3: 5
  roll 4: 3
raw nextInt: 4299401598188713652
Three nextFloat draws:
  draw 0: 0.898320862390934
  draw 1: 0.4722541960987271
  draw 2: 0.6818400769746191
```

Because the seed is fixed (`2026`), those rolls are the same on every run and on both Rust backends.

## A generator of your own: `new Rng(seed)` (DEC-656)

The `Random.*` draws share one global generator, so a library that draws numbers moves the stream of the
program that calls it. Under `phg serve` a seed set in a request ends with that request (DEC-865). An `Rng` is a generator of its own:

```phorj
import Core.Random.Rng;      // or write `Random.Rng` after `import Core.Random;`

new Rng(seed: int)
rng.nextInt() -> int                      // a non-negative int
rng.nextFloat() -> float                  // a dyadic value in [0.0, 1.0)
rng.intBetween(lo: int, hi: int) -> int   // inclusive; hi < lo is a fault
```

`new Rng(s)` draws exactly the numbers `Random.seed(s)` gives the global generator, and never moves the
global one. Run [`rng.phg`](rng.phg):

```console
$ phg run examples/random/rng.phg
first:  jack ten ace queen king
second: same
global untouched: true
roll 0: 1 (global 1)
roll 1: 6 (global 6)
roll 2: 4 (global 4)
float: 0.7006757368906463
```

`Rng` is a Phorj class in the `Core.Random` prelude (the same xorshift64 written in Phorj), so the
transpiled PHP carries it as a class and needs no helper. A fault inside it (`intBetween` with `hi` below
`lo`) reports a line of the prelude, with your call one frame down in the trace. To start a stream again,
build a new `Rng`; re-seeding one in place is an open question (DEC-685). Its methods do not run on the JIT
yet (the JIT has no bitwise operators), so a draw costs about a microsecond.

## Byte-identical across all three backends

Like every other example, `dice.phg` is **byte-identity-gated** (2026-06-27): the interpreter, the
bytecode VM, **and the transpiled PHP** print exactly the same bytes (`tests/differential.rs`). The
transpiler hand-rolls the **same** `xorshift64` as the Rust kernel (`__phorj_rng_*` helpers) instead
of PHP's Mersenne-Twister, so a seeded sequence reproduces identically everywhere — reproducibility
survives transpile. (Earlier this module was quarantined because it emitted `mt_srand`/`mt_rand`, whose
sequence couldn't match; that divergence is gone.)

## Notes

- **Deterministic by design.** There is no entropy source — seeding is explicit, and an unseeded
  program still starts from a fixed state (`GOLDEN`). (An entropy-seeded constructor would be an impure
  add-on, and would re-introduce quarantine.)
- **The kernel.** A `xorshift64` generator (XOR + shifts only, no overflow, no float), with every
  value masked to a non-negative `int` (`< 2^63`). The PHP emission masks the `>> 7` (PHP `>>` is
  arithmetic, Rust's `u64 >>` is logical) and writes `GOLDEN` as its signed-i64 reinterpretation.
- **Bounds.** `intBetween(lo, hi)` is inclusive on both ends; `hi < lo` is a fault.
- **`nextFloat`.** Returns the top 53 bits of a step / `2^53` — a dyadic fraction `k / 2^53`, which is
  *exactly* representable in `f64`, so the identical division is exact in PHP too. That keeps it
  byte-identical (an irrational float like `sqrt(2)` would not be — see `KNOWN_ISSUES.md`).
- **Transpiled PHP.** `seed` → `__phorj_rng_seed`; `nextInt` → `__phorj_rng_next()`; `nextFloat` →
  `__phorj_rng_next_float()`; `intBetween` → `__phorj_rng_int_between(lo, hi)` — all over a shared
  by-reference function-static state.
