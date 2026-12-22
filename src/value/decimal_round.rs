//! Decimal rounding kernels: the rounding modes, `round_div`, `Decimal.div`, `Decimal.round`, the
//! decimal-to-int conversions and their power-of-ten helpers (split out of `decimal.rs` by cohesion).

use super::dec_parts;
use super::*;

/// The seven rounding modes a `Decimal.div`/`Decimal.round` accepts (M-NUM S2). The injected
/// `RoundingMode` enum's variant *names* map onto these — the natives read `Value::Enum.variant` and
/// project it here via [`RoundMode::from_variant`], so the rounding kernel is variant-name-agnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundMode {
    /// Ties away from zero (`2.5 -> 3`, `-2.5 -> -3`).
    HalfUp,
    /// Ties toward zero (`2.5 -> 2`, `-2.5 -> -2`).
    HalfDown,
    /// Ties to the nearest even digit — banker's rounding (`2.5 -> 2`, `3.5 -> 4`).
    HalfEven,
    /// Always away from zero (`2.1 -> 3`, `-2.1 -> -3`).
    Up,
    /// Always toward zero — truncate (`2.9 -> 2`, `-2.9 -> -2`); equals a raw `bcdiv`.
    Down,
    /// Always toward `+∞` (`2.1 -> 3`, `-2.9 -> -2`).
    Ceiling,
    /// Always toward `-∞` (`2.9 -> 2`, `-2.1 -> -3`).
    Floor,
}

impl RoundMode {
    /// Map a `RoundingMode` enum variant name to a [`RoundMode`], or `None` for an unknown variant
    /// (checker-unreachable — the injected enum has exactly these seven variants and the native's
    /// signature requires a `RoundingMode`; handled defensively rather than panicking, EV-7).
    pub fn from_variant(variant: &str) -> Option<RoundMode> {
        Some(match variant {
            "HalfUp" => RoundMode::HalfUp,
            "HalfDown" => RoundMode::HalfDown,
            "HalfEven" => RoundMode::HalfEven,
            "Up" => RoundMode::Up,
            "Down" => RoundMode::Down,
            "Ceiling" => RoundMode::Ceiling,
            "Floor" => RoundMode::Floor,
            _ => return None,
        })
    }
}

/// Round the exact rational `n / d` to an integer under `mode` (M-NUM S2) — the single-sourced
/// rounding primitive both backends call and the PHP `__phorj_dec_div`/`_round` helpers replicate
/// step-for-step. The caller guarantees `d != 0` (a zero divisor is the `FAULT_DECIMAL_DIV_ZERO`
/// fault, checked before this). Any `checked_*` overflow ⇒ [`FAULT_DECIMAL_OVERFLOW`].
///
/// The half-decision compares `|rem|` against `d - |rem|` (both non-negative, so no `2*rem`
/// doubling that could overflow `i128`). i128 MIN edges are handled via `unsigned_abs`/`checked_neg`
/// — never a bare `-x` or `x.abs()`.
pub fn round_div(n: i128, d: i128, mode: RoundMode) -> Result<i128, String> {
    // 1. Normalise the divisor's sign so `d > 0`; the quotient sign is unchanged. `d == 0` is the
    //    caller's responsibility (div-by-zero fault).
    let (n, d) = if d < 0 {
        (
            n.checked_neg().ok_or(FAULT_DECIMAL_OVERFLOW)?,
            d.checked_neg().ok_or(FAULT_DECIMAL_OVERFLOW)?,
        )
    } else {
        (n, d)
    };
    // 2. Truncating quotient + dividend-signed remainder (matches BCMath `bcdiv`/`bcmod`).
    let q = n / d; // d != 0 here, and d > 0 so no MIN/-1 overflow
    let rem = n % d;
    if rem == 0 {
        return Ok(q); // exact
    }
    // `s` = sign of the dividend (and of the exact quotient): the direction "away from zero".
    let s: i128 = if n > 0 { 1 } else { -1 };
    // Magnitudes for the half-comparison. `d > 0`, so `d` is its own magnitude; `|rem| <= d - 1 < d`,
    // so `d - abs_rem` is `>= 1 > 0` and never underflows.
    let abs_rem =
        i128::try_from(rem.unsigned_abs()).map_err(|_| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let complement = d - abs_rem; // safe: 0 < abs_rem < d
    let bump = |q: i128, by: i128| q.checked_add(by).ok_or(FAULT_DECIMAL_OVERFLOW.to_string());
    let result = match mode {
        RoundMode::Down => q,
        RoundMode::Up => bump(q, s)?,
        RoundMode::Ceiling => {
            if n > 0 {
                bump(q, 1)?
            } else {
                q
            }
        }
        RoundMode::Floor => {
            if n < 0 {
                bump(q, -1)?
            } else {
                q
            }
        }
        RoundMode::HalfUp => {
            if abs_rem >= complement {
                bump(q, s)?
            } else {
                q
            }
        }
        RoundMode::HalfDown => {
            if abs_rem > complement {
                bump(q, s)?
            } else {
                q
            }
        }
        RoundMode::HalfEven => match abs_rem.cmp(&complement) {
            Ordering::Greater => bump(q, s)?,
            Ordering::Less => q,
            // Exact tie: round to even — bump only if `q` is currently odd.
            Ordering::Equal => {
                if q % 2 != 0 {
                    bump(q, s)?
                } else {
                    q
                }
            }
        },
    };
    Ok(result)
}

/// `Decimal.div(a, b, scale, mode)` (M-NUM S2): the exact rational `a / b`, rounded to `scale`
/// fractional digits under `mode`. Computes `N = a.unscaled * 10^(b.scale + scale)` and
/// `D = b.unscaled * 10^a.scale` (both checked), then `round_div(N, D, mode)` at `scale`.
/// `b == 0` ⇒ [`FAULT_DECIMAL_DIV_ZERO`]; `scale < 0` ⇒ [`FAULT_DECIMAL_SCALE`]; any i128 overflow ⇒
/// [`FAULT_DECIMAL_OVERFLOW`]. Mirrored by the PHP `__phorj_dec_div` helper.
pub fn decimal_div(a: &Value, b: &Value, scale: i64, mode: RoundMode) -> Result<Value, String> {
    let (au, sa) = dec_parts(a).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (bu, sb) = dec_parts(b).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let out_scale = scale_u8(scale)?;
    if bu == 0 {
        return Err(FAULT_DECIMAL_DIV_ZERO.to_string());
    }
    // N = au * 10^(sb + out_scale); D = bu * 10^sa. Both exponents are non-negative `u8` sums.
    let n_exp = u32::from(sb)
        .checked_add(u32::from(out_scale))
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let n = pow10_mul(au, n_exp)?;
    let d = pow10_mul(bu, u32::from(sa))?;
    let unscaled = round_div(n, d, mode)?;
    Ok(Value::Decimal {
        unscaled,
        scale: out_scale,
    })
}

/// `Decimal.round(d, scale, mode)` (M-NUM S2): re-scale `d` to exactly `scale` fractional digits.
/// Scaling up (`scale >= d.scale`) is exact (`unscaled * 10^Δ`, checked, no rounding); scaling down
/// rounds via `round_div(unscaled, 10^Δ, mode)`. `scale < 0` ⇒ [`FAULT_DECIMAL_SCALE`]; overflow ⇒
/// [`FAULT_DECIMAL_OVERFLOW`]. Mirrored by the PHP `__phorj_dec_round` helper.
pub fn decimal_round(d: &Value, scale: i64, mode: RoundMode) -> Result<Value, String> {
    let (du, sd) = dec_parts(d).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let out_scale = scale_u8(scale)?;
    let unscaled = if out_scale >= sd {
        // Exact up-scale: multiply by 10^(out_scale - sd).
        pow10_mul(du, u32::from(out_scale - sd))?
    } else {
        // Down-scale: divide by 10^(sd - out_scale) with rounding.
        let divisor = pow10(u32::from(sd - out_scale))?;
        round_div(du, divisor, mode)?
    };
    Ok(Value::Decimal {
        unscaled,
        scale: out_scale,
    })
}

/// `Convert.decimalToInt(decimal)` (M-NUM S3): the decimal's integer part, truncated toward zero
/// (drop the fraction), or `None` if that integer part is outside the i64 range. Computed exactly on
/// the i128 carrier — `unscaled / 10^scale` truncates toward zero (i128 `/` rounds toward zero, like
/// PHP `intdiv`/`bcdiv`), then `i64::try_from` range-checks. No string parsing, no BCMath. Single-
/// sourced; mirrored by the PHP `__phorj_dec_to_int` helper (which splits the carrier string before
/// the dot). A non-decimal value is checker-unreachable (handled defensively as `None`).
pub fn decimal_to_int(d: &Value) -> Option<i64> {
    let (unscaled, scale) = match d {
        Value::Decimal { unscaled, scale } => (*unscaled, *scale),
        _ => return None,
    };
    // 10^scale fits i128 for any realistic scale; an absurd scale (>38) overflows pow → None.
    let divisor = 10i128.checked_pow(u32::from(scale))?;
    let int_part = unscaled / divisor; // i128 `/` truncates toward zero
    i64::try_from(int_part).ok()
}

/// `decimal as int` (M4 as-matrix) — **exact-or-null**: `Some(i)` only when the decimal has a zero
/// fractional part and the integer is in i64 range (`3.00d → 3`, `3.50d → None`). Unlike
/// [`decimal_to_int`] (truncate, used by `Convert.decimalToInt`), it never drops a fraction silently
/// — the `as` "no silent loss" rule. Mirrored by the PHP `__phorj_dec_to_int_exact` helper.
pub fn decimal_to_int_exact(d: &Value) -> Option<i64> {
    let (unscaled, scale) = match d {
        Value::Decimal { unscaled, scale } => (*unscaled, *scale),
        _ => return None,
    };
    let divisor = 10i128.checked_pow(u32::from(scale))?;
    if unscaled % divisor != 0 {
        return None; // non-integral → null (exact-or-null)
    }
    i64::try_from(unscaled / divisor).ok()
}

/// `10^exp` as a checked `i128`, [`FAULT_DECIMAL_OVERFLOW`] on overflow (M-NUM S2 helper).
fn pow10(exp: u32) -> Result<i128, String> {
    10i128
        .checked_pow(exp)
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())
}

/// `value * 10^exp` as a checked `i128`, [`FAULT_DECIMAL_OVERFLOW`] on overflow (M-NUM S2 helper).
fn pow10_mul(value: i128, exp: u32) -> Result<i128, String> {
    value
        .checked_mul(pow10(exp)?)
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())
}

/// Validate + narrow a `scale` argument (an `int`, so `i64`) to the `u8` a `Value::Decimal` stores.
/// A negative scale is [`FAULT_DECIMAL_SCALE`]; a scale past `u8::MAX` (255, far beyond any realistic
/// money use) is also [`FAULT_DECIMAL_SCALE`] (M-NUM S2). The PHP helpers throw on `scale < 0` too.
fn scale_u8(scale: i64) -> Result<u8, String> {
    u8::try_from(scale).map_err(|_| FAULT_DECIMAL_SCALE.to_string())
}
