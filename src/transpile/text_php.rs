//! PHP transpiler — text helpers over whole characters: `__phorj_char_span` (gated by `uses_char_span`)
//! and `__phorj_utf8_scrub` (gated by `uses_utf8_scrub`); the edge-input helpers it also emits are in
//! `text_edge_php.rs`.

use super::text_edge_php::*;
use super::*;

impl Transpiler {
    pub(super) fn emit_text_helpers(&mut self) {
        for (used, helper) in [
            (self.gates.uses_char_span, CHAR_SPAN),
            (self.gates.uses_utf8_scrub, UTF8_SCRUB),
            (self.gates.uses_split_once, SPLIT_ONCE),
            (self.gates.uses_whole_text, WHOLE_TEXT),
            (self.gates.uses_base64_decode, BASE64_DECODE),
            (self.gates.uses_levenshtein, LEVENSHTEIN),
            (self.gates.uses_similar_text, SIMILAR_TEXT),
        ] {
            if used {
                for line in helper.lines() {
                    self.line(line);
                }
            }
        }
    }
}

/// `$count`: how many leading characters of `$s` are in `$set`; otherwise the rest of `$s` from its first
/// character in `$set`, or null. PHP's `strspn`/`strcspn` compare bytes, which is the same thing for an
/// ASCII set only: no byte of a longer character is ASCII.
const CHAR_SPAN: &str = r#"function __phorj_char_span($s, $set, $count) {
if (preg_match('/[\x80-\xFF]/', $set) === 0) {
if ($count) { return strspn($s, $set); }
$i = strcspn($s, $set);
return $i === strlen($s) ? null : substr($s, $i);
}
$in = array_flip(preg_split('//u', $set, -1, PREG_SPLIT_NO_EMPTY));
$n = 0;
for ($i = 0, $e = strlen($s); $i < $e; $i += $l, $n++) {
$b = ord($s[$i]);
$l = $b < 0x80 ? 1 : ($b < 0xE0 ? 2 : ($b < 0xF0 ? 3 : 4));
$has = isset($in[substr($s, $i, $l)]);
if ($count && !$has) { return $n; }
if (!$count && $has) { return substr($s, $i); }
}
return $count ? $n : null;
}"#;

/// Bytes from outside as text: each maximal part that is not UTF-8 becomes one U+FFFD, as Rust's
/// `String::from_utf8_lossy` does. The pattern skips what is valid, then takes the longest valid prefix of a
/// broken character, or one byte.
const UTF8_SCRUB: &str = r#"function __phorj_utf8_scrub($s) {
if (preg_match('//u', $s) === 1) { return $s; }
$three = '\xE0[\xA0-\xBF]|[\xE1-\xEC\xEE\xEF][\x80-\xBF]|\xED[\x80-\x9F]';
$four = '\xF0[\x90-\xBF]|[\xF1-\xF3][\x80-\xBF]|\xF4[\x80-\x8F]';
$valid = '[\x00-\x7F]++|[\xC2-\xDF][\x80-\xBF]|(?:' . $three . ')[\x80-\xBF]|(?:' . $four . ')[\x80-\xBF]{2}';
return preg_replace('/(?:' . $valid . ')(*SKIP)(*FAIL)|(?:' . $four . ')[\x80-\xBF]?|' . $three . '|[\x80-\xFF]/', "\u{FFFD}", $s);
}"#;
