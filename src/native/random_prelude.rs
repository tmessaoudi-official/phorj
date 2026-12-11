//! `Core.Random.Rng` (DEC-656) — a seeded generator the caller owns, colocated with the global
//! generator it mirrors (`random.rs`), the way `fs_prelude.rs` sits beside the filesystem natives.
//!
//! Two parts of a program (or a test and the code under it) each draw a reproducible stream without
//! sharing the process-wide one. The class is plain Phorj over the same `xorshift64` as `random.rs`:
//! the seed mix (`seed ^ GOLDEN`, a zero state falling back to `GOLDEN`), the 63-bit `nextInt`, the
//! 53-bit `nextFloat` and the three `intBetween` spans are the native's, so `new Rng(s)` draws exactly
//! what `Random.seed(s)` makes the global draw (`tests/rng.rs` prints the two side by side on every
//! leg). `GOLDEN` is written as its signed value, -7046029254386353131. Phorj's `>>` is arithmetic and
//! `<<` wraps (PHP semantics), so the logical `>> 7` of the native masks off the 7 sign-extended bits,
//! as the PHP twin `__phorj_rng_step` does. Being plain Phorj, the class runs on every leg and
//! transpiles with no helper.
//!
//! `seed` is not a method (an instance is seeded once, by its constructor); whether a re-seed belongs
//! on the instance is PENDING (DEC-656, the register row). A fault inside the class reports a line of
//! this prelude with the caller one frame down in the trace, like every prelude fault (readiness plan
//! §5e).
pub(crate) const RANDOM_PRELUDE: &str = r#"
class Rng {
  private mutable int state = 0;
  constructor(int seed) {
    mutable int s = seed ^ -7046029254386353131;
    if (s == 0) { s = -7046029254386353131; }
    this.state = s;
  }
  // A non-negative int, from 0 to the largest int.
  function nextInt(): int { return this.step() & 9223372036854775807; }
  // A float in [0, 1): the top 53 bits of a 63-bit draw, so every value is exact.
  function nextFloat(): float {
    return ((this.step() & 9223372036854775807) >> 10) as float / 9007199254740992.0;
  }
  // An int from lo to hi, both included; faults when hi is below lo.
  function intBetween(int lo, int hi): int {
    if (hi < lo) { panic("Rng.intBetween: hi must be >= lo"); }
    if (lo >= 0 || hi <= lo + 9223372036854775807) {
      int d = hi - lo;
      if (d < 9223372036854775807) { return lo + this.nextInt() % (d + 1); }
      return lo + this.nextInt();
    }
    mutable int x = this.step();
    while (x < lo || x > hi) { x = this.step(); }
    return x;
  }
  private function step(): int {
    mutable int x = this.state;
    x = x ^ (x << 13);
    x = x ^ ((x >> 7) & 144115188075855871);
    x = x ^ (x << 17);
    this.state = x;
    return x;
  }
}
"#;
