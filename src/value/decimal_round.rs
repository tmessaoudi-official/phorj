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
    // The dividend's sign is the quotient's (`d > 0`). The half test compares `|rem|` against
    // `d - |rem|`, so no `2*rem` doubling can overflow.
    let abs_rem = rem.unsigned_abs();
    let half = abs_rem.cmp(&(d.unsigned_abs() - abs_rem));
    round_tail(q, n < 0, half, mode)
}

/// The rounding step `round_div` and [`decimal_div`] share: `q` is the truncated quotient of an
/// INEXACT division, `neg` its sign, `half` how the remainder compares with the half-way point.
fn round_tail(q: i128, neg: bool, half: Ordering, mode: RoundMode) -> Result<i128, String> {
    // `s` is the direction away from zero.
    let s: i128 = if neg { -1 } else { 1 };
    let bump = |by: i128| q.checked_add(by).ok_or(FAULT_DECIMAL_OVERFLOW.to_string());
    Ok(match mode {
        RoundMode::Down => q,
        RoundMode::Up => bump(s)?,
        RoundMode::Ceiling if !neg => bump(1)?,
        RoundMode::Floor if neg => bump(-1)?,
        RoundMode::Ceiling | RoundMode::Floor => q,
        RoundMode::HalfUp if half != Ordering::Less => bump(s)?,
        RoundMode::HalfDown if half == Ordering::Greater => bump(s)?,
        RoundMode::HalfUp | RoundMode::HalfDown => q,
        RoundMode::HalfEven => match half {
            Ordering::Greater => bump(s)?,
            Ordering::Less => q,
            // Exact tie: round to even — bump only if `q` is currently odd.
            Ordering::Equal if q % 2 != 0 => bump(s)?,
            Ordering::Equal => q,
        },
    })
}

/// `(10·r) / d` and `(10·r) mod d` for `r < d <= 2^127`, without forming `10·r` (which can pass
/// `u128::MAX`): `10·r = 5·(2·r)`, and `2·r < 2^128` splits as `q0·d + r0`; the five `r0` are then
/// added one at a time, each sum staying under `2·d <= 2^128`.
pub(super) fn mul10_divmod(r: u128, d: u128) -> (u128, u128) {
    let t = r * 2;
    let (q0, r0) = (t / d, t % d);
    let (mut acc, mut carry) = (0u128, 0u128);
    for _ in 0..5 {
        acc += r0;
        if acc >= d {
            acc -= d;
            carry += 1;
        }
    }
    (5 * q0 + carry, acc)
}

/// `Decimal.div(a, b, scale, mode)` (M-NUM S2): the exact rational `a / b`, rounded to `scale`
/// fractional digits under `mode`: `N = a.unscaled * 10^(b.scale + scale)` over
/// `D = b.unscaled * 10^a.scale`, divided without forming either when it would pass i128.
/// `b == 0` ⇒ [`FAULT_DECIMAL_DIV_ZERO`]; `scale < 0` ⇒ [`FAULT_DECIMAL_SCALE`]; any i128 overflow ⇒
/// [`FAULT_DECIMAL_OVERFLOW`]. Mirrored by the PHP `__phorj_dec_div` helper.
pub fn decimal_div(a: &Value, b: &Value, scale: i64, mode: RoundMode) -> Result<Value, String> {
    let (au, sa) = dec_parts(a).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (bu, sb) = dec_parts(b).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let out_scale = scale_u8(scale)?;
    if bu == 0 {
        return Err(FAULT_DECIMAL_DIV_ZERO.to_string());
    }
    // The exact quotient is `au·10^(sb + out_scale) / (bu·10^sa)`. The common case forms both and
    // rounds once; only when either passes i128 does the long division run.
    let n_exp = u32::from(sb) + u32::from(out_scale);
    let unscaled = match (pow10_mul(au, n_exp), pow10_mul(bu, u32::from(sa))) {
        (Ok(n), Ok(d)) => round_div(n, d, mode)?,
        _ => div_long(au, n_exp, bu, u32::from(sa), mode)?,
    };
    Ok(Value::Decimal {
        unscaled,
        scale: out_scale,
    })
}

/// `round(au·10^n_exp / (bu·10^d_exp))` under `mode`, for when either scaled operand passes i128
/// while the quotient fits (DECIMAL-INTERMEDIATE-OVERFLOW): the common power of ten is cancelled
/// and the rest is done on u128 magnitudes, so one side keeps a power of ten. `bu != 0`.
fn div_long(au: i128, n_exp: u32, bu: i128, d_exp: u32, mode: RoundMode) -> Result<i128, String> {
    let common = n_exp.min(d_exp);
    let (n_exp, d_exp) = (n_exp - common, d_exp - common);
    let neg = (au < 0) != (bu < 0);
    let (a_mag, b_mag) = (au.unsigned_abs(), bu.unsigned_abs());
    let (q_mag, half) = if a_mag == 0 {
        (0, None)
    } else if d_exp == 0 {
        // Long division of `a_mag·10^n_exp` by `b_mag`, one decimal digit at a time.
        let (mut q, mut r) = (a_mag / b_mag, a_mag % b_mag);
        for _ in 0..n_exp {
            let (digit, rest) = mul10_divmod(r, b_mag);
            q = q
                .checked_mul(10)
                .and_then(|q| q.checked_add(digit))
                .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
            r = rest;
        }
        (q, (r != 0).then(|| r.cmp(&(b_mag - r))))
    } else {
        // `a_mag / (b_mag·10^d_exp)`. A divisor past u128 exceeds `2·a_mag`: quotient 0, under half.
        match 10u128.checked_pow(d_exp).and_then(|p| b_mag.checked_mul(p)) {
            Some(d) => {
                let r = a_mag % d;
                (a_mag / d, (r != 0).then(|| r.cmp(&(d - r))))
            }
            None => (0, Some(Ordering::Less)),
        }
    };
    let q = if neg {
        0i128.checked_sub_unsigned(q_mag)
    } else {
        i128::try_from(q_mag).ok()
    }
    .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    match half {
        None => Ok(q),
        Some(half) => round_tail(q, neg, half, mode),
    }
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
        // Past i128 the divisor `10^Δ` (Δ >= 39) is over twice any `du`: the quotient is 0 and the
        // remainder under half, so only the direction matters (DECIMAL-INTERMEDIATE-OVERFLOW).
        match pow10(u32::from(sd - out_scale)) {
            Ok(divisor) => round_div(du, divisor, mode)?,
            Err(_) if du == 0 => 0,
            Err(_) => round_tail(0, du < 0, Ordering::Less, mode)?,
        }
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
    // Past scale 38, `10^scale` outranges every i128, so the integer part is 0.
    let Some(divisor) = 10i128.checked_pow(u32::from(scale)) else {
        return Some(0);
    };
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
    // Past scale 38 only zero is integral (`10^scale` outranges every i128).
    let Some(divisor) = 10i128.checked_pow(u32::from(scale)) else {
        return (unscaled == 0).then_some(0);
    };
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
    // Zero at any scale is zero: `10^exp` alone may pass i128 (DECIMAL-INTERMEDIATE-OVERFLOW).
    if value == 0 {
        return Ok(0);
    }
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

#[cfg(test)]
#[path = "decimal_round_tests.rs"]
mod tests;
