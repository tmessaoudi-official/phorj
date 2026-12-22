//! PHP transpiler — the `__phorj_wordwrap` helper, gated by `uses_wordwrap`.
//!
//! **This deliberately does NOT call PHP's own `wordwrap`.** That function is byte-oriented and with
//! `cut = true` splits a multi-byte character, emitting bytes that are not valid UTF-8 — verified
//! under php-8.5.9: `wordwrap("ééééééé", 3, "|", true)` gives `c3 a9 c3 7c a9 …`. A phorj `string`
//! cannot hold that, so `String.wordWrap` counts CODE POINTS (developer-ruled 2026-09-04), and this
//! helper runs the same codepoint algorithm as `native::registry_modules::wordwrap`.
//!
//! The consequence is worth stating precisely, because it is easy to describe wrongly: all three
//! legs agree byte-for-byte, so there is NO new byte-identity exception. What differs is
//! `String.wordWrap` versus PHP's `wordwrap` on multi-byte input — a semantic choice, not a break in
//! the spine. On ASCII the two are identical.

use super::*;

impl Transpiler {
    pub(super) fn emit_wordwrap_helper(&mut self) {
        if !self.gates.uses_wordwrap {
            return;
        }
        for line in WORDWRAP_HELPER.lines() {
            self.line(line);
        }
    }
}

/// The algorithm walks BYTE offsets and keeps a parallel CODEPOINT count for every width test, so the
/// text is never split into one array entry per codepoint (that exhausted PHP's 128 MB `memory_limit`
/// at a few million codepoints: TEXT-HELPERS-SPLIT-WHOLE-TEXT). `$x` is a codepoint index and `$xb` its
/// byte offset. On valid UTF-8 a byte match of the break at a codepoint boundary is a codepoint match,
/// and a space is one byte. No ASCII shortcut through PHP's own `wordwrap`: it raises a `ValueError` for
/// width 0 with `cut`, where phorj clamps the width to 1.
const WORDWRAP_HELPER: &str = r#"function __phorj_wordwrap($s, $w, $b, $c) {
$len = strlen($s); $blen = strlen($b);
if ($len === 0 || $blen === 0) { return $s; }
if ($w < 1) { $w = 1; }
$bn = preg_match_all('/[^\x80-\xbf]/', $b);
$out = ''; $ls = 0; $lsb = 0; $sp = 0; $spb = 0; $cur = 0; $curb = 0;
while ($curb < $len) {
if ($curb + $blen <= $len && substr($s, $curb, $blen) === $b) {
$out .= substr($s, $lsb, $curb + $blen - $lsb);
$cur += $bn; $curb += $blen; $ls = $cur; $lsb = $curb; $sp = $cur; $spb = $curb; continue;
}
if ($s[$curb] === ' ') {
if ($cur - $ls >= $w) {
$out .= substr($s, $lsb, $curb - $lsb) . $b;
$ls = $cur + 1; $lsb = $curb + 1;
}
$sp = $cur; $spb = $curb;
} elseif ($cur - $ls >= $w && $ls >= $sp) {
if ($c) {
$out .= substr($s, $lsb, $curb - $lsb) . $b;
$ls = $cur; $lsb = $curb; $sp = $cur; $spb = $curb;
}
} elseif ($cur - $ls >= $w && $ls < $sp) {
$out .= substr($s, $lsb, $spb - $lsb) . $b;
$ls = $sp + 1; $lsb = $spb + 1; $sp = $ls; $spb = $lsb;
}
$o = ord($s[$curb]);
$curb += $o < 0x80 ? 1 : ($o < 0xE0 ? 2 : ($o < 0xF0 ? 3 : 4));
$cur++;
}
if ($lsb !== $curb) { $out .= substr($s, $lsb); }
return $out;
}"#;
