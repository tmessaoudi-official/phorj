//! PHP helpers for the text natives whose PHP builtin accepts, refuses or counts differently from the
//! native kernel (DEC-632, DEC-847). Emitted by `text_php.rs`, each when a call needs it; the fault texts
//! are the kernel's (`native/text.rs`).

/// `explode` refuses an empty separator with its own message.
pub(super) const SPLIT_ONCE: &str = r#"function __phorj_split_once($s, $sep) {
if ($sep === '') { throw new \Error('String.splitOnce: separator must not be empty'); }
return explode($sep, $s, 2);
}"#;

/// `strtr` with two texts pairs their bytes. With a table it replaces whole keys, so characters pair.
pub(super) const TRANSLATE: &str = r#"function __phorj_translate($s, $from, $to) {
if (preg_match('/[\x80-\xFF]/', $from . $to) === 0) { return strtr($s, $from, $to); }
$from = preg_split('//u', $from, -1, PREG_SPLIT_NO_EMPTY);
$to = preg_split('//u', $to, -1, PREG_SPLIT_NO_EMPTY);
$n = min(count($from), count($to));
return $n === 0 ? $s : strtr($s, array_combine(array_slice($from, 0, $n), array_slice($to, 0, $n)));
}"#;

/// Padded base64 and nothing else: PHP's strict mode skips white space and takes text with no padding.
pub(super) const BASE64_DECODE: &str = r#"function __phorj_base64_decode($s) {
if (strlen($s) % 4 !== 0 || strcspn($s, " \t\r\n") !== strlen($s)) { return null; }
$b = base64_decode($s, true);
return $b === false ? null : $b;
}"#;

/// PHP's `levenshtein` counts bytes. Text that is not ASCII is compared character by character.
pub(super) const LEVENSHTEIN: &str = r#"function __phorj_levenshtein($a, $b) {
if (preg_match('/[\x80-\xFF]/', $a . $b) === 0) { return levenshtein($a, $b); }
$a = preg_split('//u', $a, -1, PREG_SPLIT_NO_EMPTY);
$b = preg_split('//u', $b, -1, PREG_SPLIT_NO_EMPTY);
$prev = range(0, count($b));
foreach ($a as $i => $ca) {
$cur = [$i + 1];
foreach ($b as $j => $cb) {
$cur[] = min($prev[$j] + ($ca === $cb ? 0 : 1), $prev[$j + 1] + 1, $cur[$j] + 1);
}
$prev = $cur;
}
return $prev[count($b)];
}"#;

/// PHP's `similar_text` counts bytes. Text that is not ASCII is compared character by character
/// with PHP's own search: the longest common run, then both sides of it.
pub(super) const SIMILAR_TEXT: &str = r#"function __phorj_similar_text($a, $b, $percent) {
if (preg_match('/[\x80-\xFF]/', $a . $b) === 0) {
$n = similar_text($a, $b);
$len = strlen($a) + strlen($b);
} else {
$a = preg_split('//u', $a, -1, PREG_SPLIT_NO_EMPTY);
$b = preg_split('//u', $b, -1, PREG_SPLIT_NO_EMPTY);
$len = count($a) + count($b);
$n = 0;
$todo = [[0, count($a), 0, count($b)]];
while ($todo) {
[$a0, $a1, $b0, $b1] = array_pop($todo);
$max = 0; $at = 0; $bt = 0;
for ($i = $a0; $i < $a1; $i++) {
for ($j = $b0; $j < $b1; $j++) {
$k = 0;
while ($i + $k < $a1 && $j + $k < $b1 && $a[$i + $k] === $b[$j + $k]) { $k++; }
if ($k > $max) { $max = $k; $at = $i; $bt = $j; }
}
}
if ($max === 0) { continue; }
$n += $max;
$todo[] = [$a0, $at, $b0, $bt];
$todo[] = [$at + $max, $a1, $bt + $max, $b1];
}
}
if (!$percent) { return $n; }
return $len === 0 ? 0.0 : $n * 200.0 / $len;
}"#;
