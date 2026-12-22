//! PHP transpiler — `__phorj_text_reverse`, `__phorj_str_chunk` and `__phorj_text_pad`, each behind its
//! gate.
//!
//! All count CODE POINTS, as the native `text_reverse` / `text_chunk` do, without mbstring (absent
//! under `php -n`). They never hold the whole text as one array entry per codepoint: that exhausted
//! PHP's 128 MB `memory_limit` at a few million codepoints while the native legs answered
//! (TEXT-HELPERS-SPLIT-WHOLE-TEXT). `chunk` hands ASCII text to `str_split`, whose rules are the same
//! there; other text is walked in 64 KB blocks cut on codepoint boundaries, and only one block is split at a
//! time (the `__phorj_substring` and `__phorj_cs_*` precedents).
//!
//! Split out of `runtime_php.rs`, which is grandfathered under Invariant 13 and must not grow.

use super::*;

impl Transpiler {
    pub(super) fn emit_text_split_helpers(&mut self) {
        if self.gates.uses_text_reverse {
            // NOT `strrev`: its byte reversal corrupts multibyte text (UA-1.2).
            self.line("function __phorj_text_reverse($s) {");
            self.indent += 1;
            self.line("$parts = []; $len = strlen($s);");
            self.line("for ($b = 0; $b < $len; $b = $e) {");
            self.indent += 1;
            self.line("$e = min($b + 65536, $len);");
            self.line("while ($e < $len && (ord($s[$e]) & 0xC0) === 0x80) { $e++; }");
            self.line("$parts[] = implode('', array_reverse(preg_split('//u', substr($s, $b, $e - $b), -1, PREG_SPLIT_NO_EMPTY)));");
            self.indent -= 1;
            self.line("}");
            self.line("return implode('', array_reverse($parts));");
            self.indent -= 1;
            self.line("}");
        }
        // `String.padLeft` / `padRight`: the width counts characters, and so does what is left of the pad.
        if self.gates.uses_text_pad {
            self.line("function __phorj_text_pad($s, $w, $p, $left) {");
            self.indent += 1;
            self.line("if (!preg_match('/[\\x80-\\xff]/', $s . $p)) { return str_pad($s, $w, $p, $left ? STR_PAD_LEFT : STR_PAD_RIGHT); }");
            self.line("$n = $w - preg_match_all('/./us', $s);");
            self.line("if ($n <= 0) { return $s; }");
            self.line("if ($p === '') { return str_pad('', 1, $p); }");
            self.line("$cs = preg_split('//u', $p, -1, PREG_SPLIT_NO_EMPTY);");
            self.line("$fill = str_repeat($p, intdiv($n, count($cs))) . implode('', array_slice($cs, 0, $n % count($cs)));");
            self.line("return $left ? $fill . $s : $s . $fill;");
            self.indent -= 1;
            self.line("}");
        }
        // `String.chunk(s, n)` — consecutive pieces of `n` CODE POINTS (the last may be shorter), never
        // `str_split`'s bytes on non-ASCII text (a piece would split a codepoint). `array_chunk` raises
        // the `ValueError` for `$n < 1`, matching the native fault; empty text gives [].
        if self.gates.uses_text_chunk {
            self.line("function __phorj_str_chunk($s, $n) {");
            self.indent += 1;
            self.line("if ($n < 1) { return array_chunk([], $n); }");
            self.line("if ($s === '') { return []; }");
            self.line("if (!preg_match('/[\\x80-\\xff]/', $s)) { return str_split($s, $n); }");
            self.line("$out = []; $cur = ''; $k = 0; $len = strlen($s);");
            self.line("for ($b = 0; $b < $len; $b = $e) {");
            self.indent += 1;
            self.line("$e = min($b + 65536, $len);");
            self.line("while ($e < $len && (ord($s[$e]) & 0xC0) === 0x80) { $e++; }");
            self.line("foreach (preg_split('//u', substr($s, $b, $e - $b), -1, PREG_SPLIT_NO_EMPTY) as $c) {");
            self.indent += 1;
            self.line("$cur .= $c;");
            self.line("if (++$k === $n) { $out[] = $cur; $cur = ''; $k = 0; }");
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.line("if ($k > 0) { $out[] = $cur; }");
            self.line("return $out;");
            self.indent -= 1;
            self.line("}");
        }
    }
}
