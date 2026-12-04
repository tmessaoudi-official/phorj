//! The PHP leg's float printer `__phorj_float`, which reproduces Rust's `f64` Display exactly (EV-6):
//! the shortest decimal that round-trips to the same double, in positional notation (never
//! scientific, for any magnitude), with an integer-valued float rendered without a trailing `.0`.
//! Only tier-1 PHP functions, so it is correct under `php -n`.
//!
//! The `%.{p}e` loop finds the shortest length that round-trips, but `sprintf` alone does not pick
//! the same digits at that length as Rust, in two cases (R9-K3, measured 2026-12-03: 101 of 32,800
//! random, power-of-two and tie doubles printed a different last digit, all of them in these two):
//! - **An exact decimal tie** (`2776729345073.15625` at 17 digits): `sprintf` rounds it half-even,
//!   Rust's shortest Display rounds it up. The tie is proved with integers only: the `p + 2` digits
//!   end in 5 and their value `n * 10^sc` is exactly the double (odd part times `5^k` under `2^53`,
//!   binary exponent at least -1074).
//! - **A power of two** (`2^172`): its lower rounding interval is half as wide as the upper one, so
//!   the correctly rounded candidate can fall below it while the one a unit above is inside; Rust
//!   prints that one. With a symmetric interval that neighbour can never round-trip when the
//!   nearest does not, so only a power of two tries it.

use super::*;

/// The helper's PHP, one statement per line; four leading spaces are one indent level.
const FLOAT_HELPER: &str = r#"function __phorj_float($v) {
    if (is_nan($v)) { return "NaN"; }
    if (is_infinite($v)) { return $v < 0 ? "-inf" : "inf"; }
    if ($v == 0.0) { return (fdiv(1.0, $v) < 0) ? "-0" : "0"; }
    $neg = $v < 0;
    $a = $neg ? -$v : $v;
    $bits = unpack("J", pack("E", $a))[1];
    $pow2 = ($bits & 0xFFFFFFFFFFFFF) === 0 && ($bits >> 52) > 1;
    $nearest = false;
    for ($p = 0; $p <= 16; $p++) {
        $repr = sprintf("%.{$p}e", $a);
        if ((float)$repr === $a) { $nearest = true; break; }
        if ($pow2) {
            $epos = strpos($repr, "e");
            $d = (string)((int)str_replace(".", "", substr($repr, 0, $epos)) + 1);
            $repr = $d[0] . "." . substr($d, 1) . "e" . ((int)substr($repr, $epos + 1) + strlen($d) - $p - 1);
            if ((float)$repr === $a) { break; }
        }
    }
    if ($nearest) {
        $t = sprintf("%." . ($p + 1) . "e", $a);
        $epos = strpos($t, "e");
        if ($t[$epos - 1] === "5") {
            $n = (int)str_replace(".", "", substr($t, 0, $epos));
            $et = (int)substr($t, $epos + 1);
            $sc = $et - $p - 1;
            $m = $n; $b = 0; $c = 0;
            while ($m % 2 === 0) { $m = intdiv($m, 2); $b++; }
            while ($m % 5 === 0) { $m = intdiv($m, 5); $c++; }
            for ($k = $c + $sc; $k > 0 && $m <= 1801439850948198; $k--) { $m *= 5; }
            if ($k === 0 && $m < 9007199254740992 && $b + $sc >= -1074 && (float)$m * 2.0 ** ($b + $sc) === $a) {
                $d = (string)(intdiv($n, 10) + 1);
                $up = $d[0] . "." . substr($d, 1) . "e" . ($et + strlen($d) - $p - 1);
                if ((float)$up === $a) { $repr = $up; }
            }
        }
    }
    $epos = strpos($repr, "e");
    $exp = (int)substr($repr, $epos + 1);
    $mant = str_replace(".", "", substr($repr, 0, $epos));
    $mant = rtrim($mant, "0");
    if ($mant === "") { $mant = "0"; }
    $ndig = strlen($mant);
    if ($exp >= $ndig - 1) {
        $s = $mant . str_repeat("0", $exp - ($ndig - 1));
    } elseif ($exp >= 0) {
        $s = substr($mant, 0, $exp + 1) . "." . substr($mant, $exp + 1);
    } else {
        $s = "0." . str_repeat("0", -$exp - 1) . $mant;
    }
    return $neg ? "-" . $s : $s;
}"#;

impl Transpiler {
    /// Emit `__phorj_float` at the current indent (see the module comment).
    pub(super) fn emit_float_helper(&mut self) {
        for raw in FLOAT_HELPER.lines() {
            let text = raw.trim_start();
            let depth = (raw.len() - text.len()) / 4;
            self.indent += depth;
            self.line(text);
            self.indent -= depth;
        }
    }
}
