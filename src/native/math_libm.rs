//! `Core.Math` natives whose digits must equal the C code PHP runs for the same operation. Rust's
//! `f64` methods are not always that code: `f64::atanh` is a formula over `ln_1p`, not C `atanh`;
//! `to_radians` multiplies by a folded `PI / 180` where PHP's `deg2rad` divides first; ln(x)/ln(2) is
//! not C `log2`. A last-digit difference here is a leg disagreement (R9-K4, R9-K5).
//! Split out of `math.rs`, which is over the hard cap and may not grow (Invariant 13).

use crate::value::Value;

// `log2` is `x.log2()`, the C `log2()` call, because the PHP emit `log($x, 2)` is too: PHP special-cases
// base 2 to `log2()`. It used `x.log(2.0)` (= ln(x)/ln(2)) on the opposite belief, which printed
// `Math.log2` of 2^29 as `29.000000000000004` natively and differed from PHP on 111 of 400 random
// inputs (R9-K4); libm `log2` matched PHP's `log($x, 2)` on all 400.
pub(super) fn math_log2(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Float(x)] => Ok(Value::Float(x.log2())),
        _ => Err("Math.log2 expects (float)".into()),
    }
}

// `atanh` is glibc's algorithm (`e_atanh.c`, the C `atanh()` PHP calls on the gate's platform), written
// out because `f64::atanh` is NOT a libm call and `unsafe` FFI is confined to `src/jit/`: Rust computes
// `0.5 * ln_1p(2x / (1 - x))` for every |x|, which differed from the PHP leg on 135 of 400 random
// inputs (R9-K5). This form matched PHP 8.6 and 8.5 (glibc 2.39, and the official image's 2.41) on
// 20014 inputs (±0, ±1, subnormals, out of domain); `ln_1p` is the libm `log1p` call. A libm with
// another algorithm (macOS, a later glibc) may differ in the last digit: DEC-602 PENDING.
pub(super) fn math_atanh(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Float(x)] => Ok(Value::Float(glibc_atanh(*x))),
        _ => Err("Math.atanh expects (float)".into()),
    }
}

fn glibc_atanh(x: f64) -> f64 {
    let xa = x.abs();
    let t = if xa < 0.5 {
        if xa < f64::from_bits(0x3E30_0000_0000_0000) {
            return x; // |x| < 2^-28: atanh(x) rounds to x itself
        }
        let t = xa + xa;
        0.5 * (t + t * xa / (1.0 - xa)).ln_1p()
    } else if xa < 1.0 {
        0.5 * ((xa + xa) / (1.0 - xa)).ln_1p()
    } else if xa == 1.0 {
        f64::INFINITY
    } else {
        f64::NAN // |x| > 1, or x is NaN
    };
    t.copysign(x)
}

// PHP's `deg2rad` is `(x / 180.0) * M_PI` and `rad2deg` is `(x / M_PI) * 180.0`; Rust's
// `to_radians`/`to_degrees` multiply by a folded constant, which differed from the PHP leg in the
// last digit on 116 and 101 of 400 random inputs. Two IEEE operations in PHP's order agree on every
// platform.
pub(super) fn math_deg_to_rad(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Float(x)] => Ok(Value::Float((x / 180.0) * std::f64::consts::PI)),
        _ => Err("Math.degToRad expects (float)".into()),
    }
}

pub(super) fn math_rad_to_deg(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Float(x)] => Ok(Value::Float((x / std::f64::consts::PI) * 180.0)),
        _ => Err("Math.radToDeg expects (float)".into()),
    }
}
