//! The PHP leg's checked integer helpers. phorj int arithmetic faults on overflow (DEC-255) where
//! bare PHP silently promotes to float, so `+`/`-`/`*`/negation, `%` by `-1` (DEC-560) and `**`
//! (R9-AE-1) go through `__phorj_checked_*` when both operands are statically `int`. `**` on two
//! floats and `Math.pow` go through `__phorj_float_pow` (FLOAT-POW-ZERO-NEGATIVE).

use super::*;

impl Transpiler {
    /// Emit the gated `__phorj_checked_*` helpers.
    pub(super) fn emit_checked_int_helpers(&mut self) {
        if self.gates.uses_checked_arith {
            // DEC-255: phorj int arithmetic is checked (overflow faults). Bare PHP int `+`/`-`/`*`/neg
            // silently PROMOTES to float on overflow (exit 0), so these helpers detect that promotion
            // (`is_float` of an int-int result ⇒ overflow) and THROW, matching phorj's fault. In-range
            // results stay int and pass through unchanged → stdout byte-identical.
            for (name, expr) in [
                ("__phorj_checked_add($a, $b)", "$a + $b"),
                ("__phorj_checked_sub($a, $b)", "$a - $b"),
                ("__phorj_checked_mul($a, $b)", "$a * $b"),
                ("__phorj_checked_neg($a)", "-$a"),
            ] {
                self.line(&format!("function {name} {{"));
                self.indent += 1;
                self.line(&format!("$r = {expr};"));
                self.line("if (is_float($r)) { throw new \\ArithmeticError('integer overflow'); }");
                self.line("return $r;");
                self.indent -= 1;
                self.line("}");
            }
        }
        if self.gates.uses_checked_rem {
            // DEC-560: `PHP_INT_MIN % -1` is `0` in PHP; phorj faults (the quotient overflows). A zero
            // divisor still reaches PHP's own `%`, which throws `DivisionByZeroError` like phorj.
            self.line("function __phorj_checked_rem($a, $b) {");
            self.indent += 1;
            self.line("if ($b === -1 && $a === PHP_INT_MIN) { throw new \\ArithmeticError('integer overflow'); }");
            self.line("return $a % $b;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_checked_pow {
            // R9-AE-1: `value::int_pow` faults on a negative exponent (the result cannot be the typed
            // `int` `**` promises) and on overflow, an exponent past `u32::MAX` included; bare PHP
            // `**`/`pow` return a float for both (`2 ** -1` is `0.5`). For -1, 0 and 1 only the
            // exponent's parity counts. Shared by `**` and `Math.integerPower`.
            self.line("function __phorj_checked_pow($a, $b) {");
            self.indent += 1;
            self.line(&format!(
                "if ($b < 0) {{ throw new \\Error('{}'); }}",
                crate::value::faults::FAULT_NEGATIVE_EXPONENT
            ));
            self.line("if ($b > 1 && $a >= -1 && $a <= 1) { return $b % 2 === 0 ? $a * $a : $a; }");
            self.line(&format!(
                "if ($b > 4294967295) {{ throw new \\ArithmeticError('{}'); }}",
                crate::value::faults::FAULT_INT_OVERFLOW
            ));
            self.line("$r = $a ** $b;");
            self.line(&format!(
                "if (is_float($r)) {{ throw new \\ArithmeticError('{}'); }}",
                crate::value::faults::FAULT_INT_OVERFLOW
            ));
            self.line("return $r;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_float_pow {
            // FLOAT-POW-ZERO-NEGATIVE: a zero base to a negative power is +-inf on every leg (IEEE 754
            // `pow`: -inf only for -0.0 to a negative odd integer), but PHP 8.4+ `**`/`pow` also print
            // a deprecation notice on stdout. This returns the value without it; every other pair is
            // PHP's own `**`, which never faults on floats. Shared by float `**` and `Math.pow`.
            self.line("function __phorj_float_pow($a, $b) {");
            self.indent += 1;
            self.line("if ($a == 0 && $b < 0) {");
            self.indent += 1;
            self.line("$odd = is_finite($b) && floor($b) == $b && fmod($b, 2.0) != 0.0;");
            self.line("return ($odd && fdiv(1.0, $a) < 0) ? -INF : INF;");
            self.indent -= 1;
            self.line("}");
            self.line("return $a ** $b;");
            self.indent -= 1;
            self.line("}");
        }
    }
}
