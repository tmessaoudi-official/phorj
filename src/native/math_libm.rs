//! `Core.Math` natives whose digits must equal the C libm function PHP calls for the same operation.
//! Rust's `f64` methods are not always that function (`f64::atanh` is a formula over `ln_1p`), and
//! ln(x)/ln(2) is not C `log2`; a last-digit difference here is a leg disagreement (R9-K4).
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
