//! Decimal (fixed-point i128) kernels: align/scale, exact + rounded division, formatting.

use super::*;

#[path = "decimal_round.rs"]
mod round;
pub use round::*;

/// Project a `Value` operand of a decimal op onto `(unscaled, scale)`: a `Decimal` verbatim, an `Int`
/// widened to scale 0 (the `decimal op int ⇒ decimal` rule). `None` for anything else — checker-
/// unreachable (the checker guarantees decimal operands are `decimal`/`int`), handled defensively.
pub(super) fn dec_parts(v: &Value) -> Option<(i128, u8)> {
    match v {
        Value::Decimal { unscaled, scale } => Some((*unscaled, *scale)),
        Value::Int(n) => Some((i128::from(*n), 0)),
        _ => None,
    }
}

/// Multiply `unscaled` by `10^exp`, checked (an alignment that leaves `i128` range faults). Used to
/// align two decimals to a common scale before add/sub/compare.
fn dec_scale_up(unscaled: i128, exp: u8) -> Option<i128> {
    // Zero at any scale is zero: `10^exp` alone may pass i128 (DECIMAL-INTERMEDIATE-OVERFLOW).
    if unscaled == 0 {
        return Some(0);
    }
    let factor = 10i128.checked_pow(u32::from(exp))?;
    unscaled.checked_mul(factor)
}

/// Align `(a, sa)` and `(b, sb)` to the common scale `max(sa, sb)`, returning the two scaled unscaled
/// values plus that scale. `None` on an alignment overflow (i128 range) — the caller turns it into a
/// clean [`FAULT_DECIMAL_OVERFLOW`] fault. Shared by add/sub and comparison so every path aligns
/// identically.
fn dec_align(a: i128, sa: u8, b: i128, sb: u8) -> Option<(i128, i128, u8)> {
    let scale = sa.max(sb);
    let au = dec_scale_up(a, scale - sa)?;
    let bu = dec_scale_up(b, scale - sb)?;
    Some((au, bu, scale))
}

/// Exact decimal addition (M-NUM S1): result scale = `max(scales)`; align then `checked_add`. Any
/// i128 overflow (incl. the alignment) ⇒ [`FAULT_DECIMAL_OVERFLOW`]. Accepts mixed `(Decimal, Int)`
/// (the int widens to scale 0). Mirrors `bcadd($a, $b, max)`.
pub fn decimal_add(a: &Value, b: &Value) -> Result<Value, String> {
    let (au, sa) = dec_parts(a).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (bu, sb) = dec_parts(b).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (x, y, scale) =
        dec_align(au, sa, bu, sb).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let unscaled = x
        .checked_add(y)
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    Ok(Value::Decimal { unscaled, scale })
}

/// Exact decimal subtraction (M-NUM S1): result scale = `max(scales)`; align then `checked_sub`.
/// Mirrors `bcsub($a, $b, max)`. Same overflow + mixed-operand rules as [`decimal_add`].
pub fn decimal_sub(a: &Value, b: &Value) -> Result<Value, String> {
    let (au, sa) = dec_parts(a).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (bu, sb) = dec_parts(b).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (x, y, scale) =
        dec_align(au, sa, bu, sb).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let unscaled = x
        .checked_sub(y)
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    Ok(Value::Decimal { unscaled, scale })
}

/// Exact decimal multiplication (M-NUM S1): result scale = `sa + sb` (no truncation), unscaled =
/// `a.unscaled checked_mul b.unscaled`. Mirrors `bcmul($a, $b, sa + sb)`. Same overflow + mixed-
/// operand rules as [`decimal_add`]. The scale sum can't itself overflow `u8` for realistic inputs
/// (two scale-127 decimals would need ~10^254 magnitude — far past i128 — and overflow the mul long
/// before the scale add); a `u8` scale-add overflow is treated as an overflow fault, defensively.
pub fn decimal_mul(a: &Value, b: &Value) -> Result<Value, String> {
    let (au, sa) = dec_parts(a).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (bu, sb) = dec_parts(b).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let scale = sa
        .checked_add(sb)
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let unscaled = au
        .checked_mul(bu)
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    Ok(Value::Decimal { unscaled, scale })
}

/// Exact decimal remainder (bare `%`, 2026-06-27): align to `max(scales)`, then `x % y` — exact and
/// representable at that scale (no rounding, unlike `/`). A zero divisor faults
/// ([`FAULT_DECIMAL_MOD_ZERO`]); the sign follows the dividend (Rust `%` / PHP `bcmod`). Accepts a
/// mixed `(Decimal, Int)` (the int widens to scale 0). Mirrors `bcmod($a, $b, max)`.
pub fn decimal_rem(a: &Value, b: &Value) -> Result<Value, String> {
    let (au, sa) = dec_parts(a).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    let (bu, sb) = dec_parts(b).ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    if bu == 0 {
        return Err(FAULT_DECIMAL_MOD_ZERO.to_string());
    }
    let Some((x, y, scale)) = dec_align(au, sa, bu, sb) else {
        return Ok(rem_past_alignment(au, sa, bu, sb));
    };
    // `y != 0` here, so the only overflow `checked_rem` reports is `MIN % -1`, whose true
    // remainder is 0: `wrapping_rem` returns exactly that.
    Ok(Value::Decimal {
        unscaled: x.wrapping_rem(y),
        scale,
    })
}

/// `%` when aligning the scales overflows i128 (DECIMAL-INTERMEDIATE-OVERFLOW): the remainder
/// itself always fits. A divisor scaled past i128 outranges the dividend, so the dividend is the
/// remainder; a dividend scaled up by `10^Δ` is reduced modulo the divisor one digit at a time.
/// The sign follows the dividend, as `bcmod` does.
fn rem_past_alignment(au: i128, sa: u8, bu: i128, sb: u8) -> Value {
    if sa > sb {
        return Value::Decimal {
            unscaled: au,
            scale: sa,
        };
    }
    let m = bu.unsigned_abs();
    let mut r = au.unsigned_abs() % m;
    for _ in sa..sb {
        r = mul10_divmod(r, m).1;
    }
    // `r < m <= 2^127`, so it fits i128 either way.
    let mag = r as i128;
    Value::Decimal {
        unscaled: if au < 0 { -mag } else { mag },
        scale: sb,
    }
}

/// Euclidean gcd of two non-zero `u128` magnitudes (used by exact decimal division to reduce the
/// quotient fraction to lowest terms before testing termination).
fn u128_gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Bare exact-or-fault decimal division (`/`, 2026-06-27). The value `(a/b)` is returned **exactly** in
/// its minimal-scale form when the quotient terminates (`10d/4d → 2.5`, `1d/8d → 0.125`); a
/// **non-terminating** quotient (`1d/3d`) faults [`FAULT_DECIMAL_NONTERMINATING`], a zero divisor
/// faults [`FAULT_DECIMAL_DIV_ZERO`], and an exact result past `i128` range / scale 255 faults
/// [`FAULT_DECIMAL_OVERFLOW`]. (Use `Decimal.div(a, b, scale, mode)` for a *rounded* quotient.)
/// Algorithm: reduce `a/b` to lowest terms `p/q·10^(sb-sa)`; if `q` (after stripping factors of 2 and
/// 5) is not 1 the decimal repeats → fault; otherwise the exact unscaled is `p·2^(m-i)·5^(m-j)` at
/// scale derived from `max(i,j)` and the `10^(sb-sa)` factor, then trailing zeros are stripped to the
/// canonical minimal form. The emitted PHP `__phorj_dec_div_exact` (bcdiv + exactness check + strip)
/// mirrors this byte-for-byte.
pub fn decimal_div_exact(a: &Value, b: &Value) -> Result<Value, String> {
    let ovf = || FAULT_DECIMAL_OVERFLOW.to_string();
    let (au, sa) = dec_parts(a).ok_or_else(ovf)?;
    let (bu, sb) = dec_parts(b).ok_or_else(ovf)?;
    if bu == 0 {
        return Err(FAULT_DECIMAL_DIV_ZERO.to_string());
    }
    if au == 0 {
        return Ok(Value::Decimal {
            unscaled: 0,
            scale: 0,
        });
    }
    let neg = (au < 0) ^ (bu < 0);
    let mut p = au.unsigned_abs();
    let mut q = bu.unsigned_abs();
    let g = u128_gcd(p, q);
    p /= g;
    q /= g;
    // Strip factors of 2 and 5 from the reduced denominator; anything left ⇒ non-terminating.
    let mut i = 0u32;
    while q % 2 == 0 {
        q /= 2;
        i += 1;
    }
    let mut j = 0u32;
    while q % 5 == 0 {
        q /= 5;
        j += 1;
    }
    if q != 1 {
        return Err(FAULT_DECIMAL_NONTERMINATING.to_string());
    }
    let m = i.max(j);
    let mul2 = 2u128.checked_pow(m - i).ok_or_else(ovf)?;
    let mul5 = 5u128.checked_pow(m - j).ok_or_else(ovf)?;
    let mut mag = p
        .checked_mul(mul2)
        .ok_or_else(ovf)?
        .checked_mul(mul5)
        .ok_or_else(ovf)?;
    // value = mag · 10^(delta - m), delta = sb - sa. exp <= 0 ⇒ that magnitude at scale -exp; exp > 0
    // ⇒ scale 0 after multiplying in the extra factor.
    let delta = i64::from(sb) - i64::from(sa);
    let exp = delta - i64::from(m);
    let scale = if exp <= 0 {
        let s = -exp;
        if s > i64::from(u8::MAX) {
            return Err(FAULT_DECIMAL_OVERFLOW.to_string());
        }
        s as u8
    } else {
        let factor = 10u128
            .checked_pow(u32::try_from(exp).map_err(|_| ovf())?)
            .ok_or_else(ovf)?;
        mag = mag.checked_mul(factor).ok_or_else(ovf)?;
        0
    };
    // A negative result may reach 2^127 (i128::MIN), one past the positive bound.
    if mag > i128::MAX as u128 + u128::from(neg) {
        return Err(FAULT_DECIMAL_OVERFLOW.to_string());
    }
    let mut unscaled = if neg {
        (mag as i128).wrapping_neg()
    } else {
        mag as i128
    };
    // Canonical minimal form: strip trailing zeros (division has no inherent scale, unlike `* + -`),
    // matching the PHP helper's rtrim — so `2.50d / 1d` is `2.5`, not `2.50`.
    let mut scale = scale;
    while scale > 0 && unscaled % 10 == 0 {
        unscaled /= 10;
        scale -= 1;
    }
    Ok(Value::Decimal { unscaled, scale })
}

/// Decimal negation (unary `-`): negate `unscaled` (checked — `i128::MIN` would overflow). The scale
/// is preserved; rendering never produces `-0` (see [`fmt_decimal`]).
pub fn decimal_neg(unscaled: i128, scale: u8) -> Result<Value, String> {
    let unscaled = unscaled
        .checked_neg()
        .ok_or_else(|| FAULT_DECIMAL_OVERFLOW.to_string())?;
    Ok(Value::Decimal { unscaled, scale })
}

/// Numeric, **scale-insensitive** ordering of two decimal operands (mixed `decimal`/`int` allowed):
/// align to the common scale and compare unscaled. `None` if the operands aren't decimal/int
/// (checker-unreachable). An alignment overflow still orders: the scaled-up side outranges the other
/// side, so its sign decides (it used to return `None`, which made both `<` and `>` false). (M-NUM S1.)
pub fn decimal_cmp(a: &Value, b: &Value) -> Option<Ordering> {
    let (au, sa) = dec_parts(a)?;
    let (bu, sb) = dec_parts(b)?;
    match dec_align(au, sa, bu, sb) {
        Some((x, y, _)) => Some(x.cmp(&y)),
        // An alignment overflow (DECIMAL-CMP-ALIGN-OVERFLOW) only happens on the side being scaled
        // up, a non-zero value whose aligned magnitude exceeds i128 and so the other side's whole
        // range: that side's sign alone decides the order.
        None if sa < sb => Some(au.cmp(&0)),
        None => Some(0.cmp(&bu)),
    }
}

/// Render `(unscaled, scale)` as a decimal string with **exactly `scale`** fractional digits — the
/// BCMath-padding form, single-sourced so both backends agree and the emitted PHP (a BCMath result
/// string) matches. `{1999, 2}` → `"19.99"`, `{1500, 3}` → `"1.500"`, `{100, 0}` → `"100"`,
/// `{15, 4}` → `"0.0015"`. Negative values carry a leading `-`; the value `0` (any scale) **never**
/// renders `-0` (M-NUM S1).
pub fn fmt_decimal(unscaled: i128, scale: u8) -> String {
    let neg = unscaled < 0;
    // Magnitude as a string of digits. `unsigned_abs` handles `i128::MIN` without overflow.
    let digits = unscaled.unsigned_abs().to_string();
    let s = scale as usize;
    let body = if s == 0 {
        digits
    } else if digits.len() > s {
        let dot = digits.len() - s;
        format!("{}.{}", &digits[..dot], &digits[dot..])
    } else {
        // Fewer integer digits than the scale → pad with leading zeros after `0.`.
        format!("0.{}{}", "0".repeat(s - digits.len()), digits)
    };
    // Never render `-0` / `-0.00`: only prefix `-` for a genuinely non-zero magnitude.
    if neg && unscaled != 0 {
        format!("-{body}")
    } else {
        body
    }
}

/// Parse the `decimal` literal grammar at runtime for `Decimal.of(string)` (M-NUM S1) — the SAME
/// grammar the tokenizer accepts for a `…d` literal, returning `(unscaled, scale)` or `None` on a
/// malformed string or i128 overflow (so `Decimal.of` is `decimal?`). Grammar: optional sign, then
/// digits with an optional single fractional part (`12`, `12.34`, `.5`, `-0.50`); NO exponent, NO
/// underscores (a runtime string is exact, unlike a source literal), NO surrounding whitespace. The
/// scale is the count of fractional digits (trailing zeros preserved). Shared by the interpreter, the
/// VM, and mirrored by the PHP `__phorj_dec_of` PCRE helper.
pub fn decimal_of(s: &str) -> Option<(i128, u8)> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let (neg, rest) = match bytes[0] {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    if rest.is_empty() {
        return None;
    }
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    // At least one digit overall; each part must be all ASCII digits (an empty integer part like `.5`
    // is allowed, but a trailing `12.` with an empty fractional part is not — matches the tokenizer, which
    // requires a digit after the dot to treat it as a fraction).
    if let Some(f) = frac_part {
        if f.is_empty() || !f.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    if !int_part.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if int_part.is_empty() && frac_part.is_none() {
        return None;
    }
    let frac = frac_part.unwrap_or("");
    let scale = u8::try_from(frac.len()).ok()?;
    let digits = int_part.bytes().chain(frac.bytes());
    let magnitude = digits
        .map(|d| i128::from(d - b'0'))
        .try_fold(0i128, |n, d| n.checked_mul(10)?.checked_add(d))?;
    let unscaled = if neg {
        magnitude.checked_neg()?
    } else {
        magnitude
    };
    Some((unscaled, scale))
}
/// Checked integer power `base ** exp` (Phase 1 operators slice). A negative exponent faults
/// ([`FAULT_NEGATIVE_EXPONENT`] — the result can't be a typed `int`); overflow (incl. an exponent
/// too large to fit `u32`) is a clean [`FAULT_INT_OVERFLOW`], never a panic (EV-7). Single-sourced:
/// both the interpreter's `**` arm and the `Core.Math.ipow` native call this, so interp/VM
/// compute and fault identically. PHP's `**`/`pow` return `int` for the same non-negative,
/// non-overflowing domain, keeping the transpiled output byte-identical there.
pub fn int_pow(base: i64, exp: i64) -> Result<i64, String> {
    if exp < 0 {
        return Err(FAULT_NEGATIVE_EXPONENT.to_string());
    }
    // Only the parity counts for these three, whatever the size of the exponent.
    let exp = if matches!(base, -1..=1) && exp > 1 {
        2 + exp % 2
    } else {
        exp
    };
    let e = u32::try_from(exp).map_err(|_| FAULT_INT_OVERFLOW.to_string())?;
    base.checked_pow(e)
        .ok_or_else(|| FAULT_INT_OVERFLOW.to_string())
}
/// Float power `base ** exp` (Phase 1 operators slice). Floats never fault — NaN/inf are valid
/// `f64`. `powf` is C `pow` (matching PHP's `**`/`pow` on floats). Single-sourced with `Core.Math.pow`.
pub fn float_pow(base: f64, exp: f64) -> f64 {
    base.powf(exp)
}
