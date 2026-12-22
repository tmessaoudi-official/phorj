//! PHP transpiler — where and why a JSON text is malformed (DEC-503), gated by `uses_json_parse`.
//!
//! `json_decode` says neither a byte offset nor the same words on every PHP release (8.6 rewrote its
//! messages), so the failing path scans the text itself. This is the twin of
//! `ext::json::parser::fault`: the same loop over an explicit stack of open brackets, the same reasons.
//! A valid document never reaches it.

use super::*;

impl Transpiler {
    pub(super) fn emit_json_fault_helpers(&mut self) {
        if !self.gates.uses_json_parse {
            return;
        }
        for line in JSON_FAULT_HELPERS.lines() {
            self.line(line);
        }
    }
}

const JSON_FAULT_HELPERS: &str = r#"function __phorj_json_parse($s) {
    $j = __phorj_json_decode($s);
    return $j === null ? __phorj_json_failure(...__phorj_json_fault($s)) : new Result_Success($j);
}
function __phorj_json_failure($at, $reason) {
    return new Result_Failure(new JsonError("byte " . $at . ": " . $reason, $reason, $at));
}
function __phorj_json_fault($s) {
    $n = strlen($s);
    $end = [$n, 'unexpected end of input'];
    $stop = "\"\\" . implode('', array_map('chr', range(0, 31)));
    $ws = fn($i) => $i + strspn($s, " \t\n\r", $i);
    $hex = fn($i) => preg_match('/\A[0-9a-fA-F]{4}\z/', substr($s, $i, 4)) === 1 ? hexdec(substr($s, $i, 4)) : -1;
    $string = function ($i) use ($s, $n, $end, $stop, $hex) {
        $i++;
        while (true) {
            $i += strcspn($s, $stop, $i);
            if ($i >= $n) { return $end; }
            if ($s[$i] === '"') { return $i + 1; }
            if ($s[$i] !== '\\') { return [$i, 'control character in a string']; }
            if ($i + 1 >= $n) { return $end; }
            if ($s[$i + 1] === 'u') {
                $u = $hex($i + 2);
                $pair = $u >= 0xD800 && $u <= 0xDBFF;
                if ($pair) {
                    $lo = substr($s, $i + 6, 2) === '\u' ? $hex($i + 8) : -1;
                    if ($lo < 0xDC00 || $lo > 0xDFFF) { $u = -1; }
                } elseif ($u >= 0xDC00 && $u <= 0xDFFF) { $u = -1; }
                if ($u < 0) { return [$i, 'invalid `\u` escape']; }
                $i += $pair ? 12 : 6;
            } elseif (strpos('"\\/bfnrt', $s[$i + 1]) !== false) {
                $i += 2;
            } else { return [$i, 'invalid escape']; }
        }
    };
    $key = function ($i) use ($s, $n, $end, $ws, $string) {
        if ($i >= $n) { return $end; }
        if ($s[$i] !== '"') { return [$i, 'expected a string key']; }
        $i = $string($i);
        if (is_array($i)) { return $i; }
        $i = $ws($i);
        if ($i >= $n) { return $end; }
        return $s[$i] === ':' ? $i + 1 : [$i, 'expected `:`'];
    };
    $digits = function ($i) use ($s, $n, $end) {
        if ($i >= $n) { return $end; }
        $d = strspn($s, '0123456789', $i);
        return $d === 0 ? [$i, 'expected a digit'] : $i + $d;
    };
    $number = function ($i) use ($s, $digits) {
        if ($s[$i] === '-') { $i++; }
        $i = ($s[$i] ?? '') === '0' ? $i + 1 : $digits($i);
        if (!is_array($i) && ($s[$i] ?? '') === '.') { $i = $digits($i + 1); }
        if (!is_array($i) && ($s[$i] ?? '') !== '' && strpos('eE', $s[$i]) !== false) {
            $i++;
            if (($s[$i] ?? '') === '+' || ($s[$i] ?? '') === '-') { $i++; }
            $i = $digits($i);
        }
        return $i;
    };
    $open = [];
    $i = 0;
    while (true) {
        $i = $ws($i);
        if ($i >= $n) { return $end; }
        $c = $s[$i];
        if ($c === '[' || $c === '{') {
            if (count($open) + 1 >= 512) { return [$i, 'nested deeper than 511 levels']; }
            $open[] = $c;
            $i = $ws($i + 1);
            if (($s[$i] ?? '') !== ($c === '[' ? ']' : '}')) {
                if ($c === '{') {
                    $i = $key($i);
                    if (is_array($i)) { return $i; }
                }
                continue;
            }
            array_pop($open);
            $i++;
        } elseif ($c === '"') {
            $i = $string($i);
        } elseif ($c === '-' || strpos('0123456789', $c) !== false) {
            $i = $number($i);
        } elseif (substr($s, $i, 4) === 'null' || substr($s, $i, 4) === 'true') {
            $i += 4;
        } elseif (substr($s, $i, 5) === 'false') {
            $i += 5;
        } else { return [$i, 'expected a value']; }
        if (is_array($i)) { return $i; }
        while (true) {
            $i = $ws($i);
            $o = $open === [] ? '' : $open[count($open) - 1];
            if ($i >= $n) { return $o === '' ? null : $end; }
            if ($o === '') { return [$i, 'unexpected text after the value']; }
            if ($s[$i] === ($o === '[' ? ']' : '}')) {
                array_pop($open);
                $i++;
                continue;
            }
            if ($s[$i] !== ',') { return [$i, $o === '[' ? 'expected `,` or `]`' : 'expected `,` or `}`']; }
            $i++;
            if ($o === '{') {
                $i = $key($ws($i));
                if (is_array($i)) { return $i; }
            }
            break;
        }
    }
}"#;
