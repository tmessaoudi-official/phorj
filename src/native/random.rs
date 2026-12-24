//! `Core.Random` — a seeded pseudo-random generator (native-stdlib wave).
//!
//! `pure: true` (2026-06-27): the result is deterministic w.r.t. the program text — a process-global
//! xorshift64 state advanced by each call, seeded deterministically, replaying the same stream on
//! every backend. The transpiler hand-rolls the **same** xorshift64 in PHP (`__phorj_rng_*`), so a
//! seeded sequence is **byte-identical** on interp/VM/transpiled PHP and Random is gated by the
//! oracle like any other native (no longer quarantined; the prior `mt_srand`/`mt_rand` divergence is
//! gone). The PHP `>>` is arithmetic where Rust's `u64 >>` is logical, so the emitted step masks the
//! sign-extended bits (`& 0x01FFFFFFFFFFFFFF` for the `>> 7`); `GOLDEN` is emitted as its signed-i64
//! reinterpretation (the unsigned literal exceeds `PHP_INT_MAX`). Correctness is exercised in
//! `tests/random.rs` (seed determinism + `interp ≡ VM` + bounds) and `examples/random/`.
//!
//! The Rust kernel is a `xorshift64` generator: only XOR and shifts in `1..=63` (no multiply that
//! could overflow-panic in debug, no float division), and every emitted value is masked to a
//! non-negative `i64` (`< 2^63`). Seeding is deterministic and bijective (XOR with the golden-ratio
//! constant), so the same seed always replays the same stream.
//!
//! - `Random.seed(int) -> void` — reset the generator to a deterministic state for that seed.
//! - `Random.nextInt() -> int` — advance and return the raw non-negative value.
//! - `Random.nextFloat() -> float` — advance and return a value in `[0.0, 1.0)` (dyadic, exact).
//! - `Random.intBetween(int lo, int hi) -> int` — advance and return a value in `[lo, hi]` (inclusive).

use super::*;
use crate::types::Ty;
use crate::value::Value;
use std::sync::RwLock;

/// The golden-ratio odd constant (`2^64 / φ`), used to mix the seed and as the non-zero fallback (a
/// `xorshift` state must never be zero, or it sticks at zero forever).
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

/// The generator of a program that sets no seed: one for the process, so two requests of `phg serve` draw
/// different numbers. It starts at a fixed non-zero constant, so an unseeded program is still
/// deterministic. A seeded generator belongs to the program, or to the request, that set the seed
/// (`freeze.rs`, DEC-865).
static RANDOM_STATE: RwLock<u64> = RwLock::new(GOLDEN);

/// One `xorshift64` step: mutate `state` in place and return the new state. Pure shifts/XOR — no
/// overflow, no float (the plan's arithmetic constraints), so it is panic-safe in a debug build.
fn step(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Advance the global generator and return the raw value masked to a non-negative `i64` (`< 2^63`).
fn advance() -> i64 {
    advance_raw() & i64::MAX
}

/// Advance the global generator and return the whole 64-bit step as a signed `i64` (any value but 0:
/// xorshift64 never reaches the zero state). PHP's `__phorj_rng_step()` returns the same int.
fn advance_raw() -> i64 {
    if let Some(mut state) = super::freeze::random() {
        let n = step(&mut state) as i64;
        super::freeze::set_random(state);
        return n;
    }
    let mut g = RANDOM_STATE.write().unwrap_or_else(|e| e.into_inner());
    step(&mut g) as i64
}

fn random_seed(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Int(seed)] => {
            // Bijective mix; a zero result (only when `seed == GOLDEN`) falls back to GOLDEN so the
            // state is never zero.
            let mut s = (*seed as u64) ^ GOLDEN;
            if s == 0 {
                s = GOLDEN;
            }
            super::freeze::set_random(s);
            Ok(Value::Unit)
        }
        _ => Err("Random.seed expects (int)".into()),
    }
}

fn random_next(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(Value::Int(advance())),
        _ => Err("Random.nextInt expects ()".into()),
    }
}

/// Advance and return a float in `[0.0, 1.0)`. Uses the top 53 bits of the (non-negative, 63-bit)
/// step output as the mantissa, divided by `2^53` — a dyadic rational `k / 2^53` with `k < 2^53`, so
/// it is *exactly* representable in `f64` and the identical division is exact in PHP (both operands
/// exactly representable). This keeps `nextFloat` byte-identical on interp/VM/transpiled PHP,
/// unlike an irrational float (see KNOWN_ISSUES) — the value is a clean fraction, not a transcendental.
fn advance_float() -> f64 {
    // `advance()` is a non-negative i64 (< 2^63, 63 significant bits); `>> 10` keeps the top 53.
    let mantissa = (advance() as u64) >> 10;
    // 2^53 = 9007199254740992. Division of an integer < 2^53 by 2^53 is exact in IEEE-754.
    (mantissa as f64) / 9_007_199_254_740_992.0
}

fn random_next_float(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(Value::Float(advance_float())),
        _ => Err("Random.nextFloat expects ()".into()),
    }
}

fn random_int_between(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Int(lo), Value::Int(hi)] => {
            if hi < lo {
                return Err("Random.intBetween: hi must be >= lo".into());
            }
            // Three spans, mirrored by `__phorj_rng_int_between` (RANDOM-FULL-RANGE-PANIC: the span used
            // to be cast to an i64, zero for the whole int range and negative above 2^63, which panicked
            // or never reached `hi`):
            match hi.checked_sub(*lo) {
                // At most 2^63 - 1 values: the masked 63-bit draw modulo the span, the sequence it has
                // always produced.
                Some(d) if d < i64::MAX => Ok(Value::Int(lo + advance() % (d + 1))),
                // Exactly 2^63 values: the masked draw itself (what `% 2^63` gives), in range.
                Some(_) => Ok(Value::Int(lo + advance())),
                // More than 2^63 values, over half of all ints: draw whole 64-bit steps until one lands
                // in `[lo, hi]`. Uniform, fewer than two draws on average, and no arithmetic to overflow
                // (0 is never drawn, a 2^-64 bias).
                None => loop {
                    let x = advance_raw();
                    if (*lo..=*hi).contains(&x) {
                        return Ok(Value::Int(x));
                    }
                },
            }
        }
        _ => Err("Random.intBetween expects (int, int)".into()),
    }
}

// --- W3-4: CSPRNG (OS entropy) --------------------------------------------------------------------
// Tier B, `pure: false` — the result comes from OS entropy, not the program text, so these are
// quarantined from the byte-identity oracle (like `Core.Cryptography.hashPassword`) and tested with a
// statistical smoke test only. Std-only: read `/dev/urandom` directly (no dep, DEC-009). The seeded
// deterministic PRNG above stays the default/test seam (DEC-150 untouched).

fn read_urandom(n: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom")
        .map_err(|e| format!("Random.secure*: cannot open /dev/urandom: {e}"))?;
    let mut buf = crate::value::alloc::filled(&0u8, n)?;
    f.read_exact(&mut buf)
        .map_err(|e| format!("Random.secure*: entropy read failed: {e}"))?;
    Ok(buf)
}

fn secure_bytes_native(a: &[Value], _: &mut String) -> Result<Value, String> {
    match a {
        [Value::Int(n)] if *n >= 0 => {
            Ok(Value::Bytes(std::rc::Rc::new(read_urandom(*n as usize)?)))
        }
        _ => Err("Random.secureBytes expects (int n >= 0)".to_string()),
    }
}

/// Uniform integer in `[min, max]` (inclusive, like PHP `random_int`), via rejection sampling over a
/// fresh 64-bit OS draw to avoid modulo bias.
fn secure_int_native(a: &[Value], _: &mut String) -> Result<Value, String> {
    match a {
        [Value::Int(min), Value::Int(max)] if min <= max => {
            let range = (*max as i128 - *min as i128 + 1) as u128; // inclusive span, fits u128
            let limit = u128::from(u64::MAX) + 1;
            let reject_at = limit - (limit % range); // largest multiple of range ≤ 2^64
            loop {
                let draw = read_urandom(8)?;
                let r = u128::from(u64::from_le_bytes(draw.try_into().unwrap()));
                if r < reject_at {
                    return Ok(Value::Int((*min as i128 + (r % range) as i128) as i64));
                }
            }
        }
        _ => Err("Random.secureInt expects (int min, int max) with min <= max".to_string()),
    }
}

/// The `Core.Random` registry entries. The seeded PRNG is `pure: true` (2026-06-27): the PHP emission
/// **hand-rolls the same xorshift64** (`__phorj_rng_*` helpers) rather than PHP's Mersenne-Twister, so
/// a seeded sequence is **byte-identical** on interp/VM/transpiled PHP — Random rejoins the oracle
/// and reproducibility survives transpile. The kernel is still process-global state (a call depends on
/// prior calls) but *deterministic w.r.t. the program text*, which is what `pure` means here. The W3-4
/// `secure*` CSPRNG entries are `pure: false` (OS entropy) and oracle-quarantined.
pub(crate) fn random_natives() -> Vec<NativeFn> {
    vec![
        // CSPRNG (OS entropy) — impure, oracle-quarantined. PHP: random_bytes / random_int.
        NativeFn {
            module: "Core.Random",
            name: "secureBytes",
            params: vec![Ty::Int],
            ret: Ty::Bytes,
            pure: false,
            eval: NativeEval::Pure(secure_bytes_native),
            lift_from: &["random_bytes"],
            // PHP refuses a length of 0; the native answers empty bytes.
            php: |a| format!("(($__n = {}) === 0 ? '' : random_bytes($__n))", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Random",
            name: "secureInt",
            params: vec![Ty::Int, Ty::Int],
            ret: Ty::Int,
            pure: false,
            eval: NativeEval::Pure(secure_int_native),
            lift_from: &["random_int"],
            php: |a| format!("random_int({}, {})", parg(a, 0), parg(a, 1)),
        },
        NativeFn {
            module: "Core.Random",
            name: "seed",
            params: vec![Ty::Int],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(random_seed),
            lift_from: &[],
            php: |a| format!("__phorj_rng_seed({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Random",
            name: "nextInt",
            params: vec![],
            ret: Ty::Int,
            pure: true,
            eval: NativeEval::Pure(random_next),
            lift_from: &[],
            php: |_| "__phorj_rng_next()".to_string(),
        },
        NativeFn {
            module: "Core.Random",
            name: "nextFloat",
            params: vec![],
            ret: Ty::Float,
            pure: true,
            eval: NativeEval::Pure(random_next_float),
            lift_from: &[],
            php: |_| "__phorj_rng_next_float()".to_string(),
        },
        NativeFn {
            module: "Core.Random",
            name: "intBetween",
            params: vec![Ty::Int, Ty::Int],
            ret: Ty::Int,
            pure: true,
            eval: NativeEval::Pure(random_int_between),
            lift_from: &[],
            php: |a| format!("__phorj_rng_int_between({}, {})", parg(a, 0), parg(a, 1)),
        },
    ]
}

#[cfg(test)]
#[path = "random_tests.rs"]
mod tests;
