//! `__phorj_regex_repeat_divergent`, the PHP twin of `ext::regex::repeat::repeat_divergent`: the
//! repeats PCRE reads differently from the native engines, refused on every leg. The two are ports of
//! one scan and change together (`tests/php_leg_edges/regex_repeats.rs` runs one list of patterns through both).

/// A piece is `[kind, can match nothing, matches nothing before another way, captures, one lazy repeat]`;
/// a group is `[captures itself, look-around, captures inside, branches, done: nothing, done: nothing first,
/// nothing, nothing first, pieces, one lazy repeat]`.
pub(super) const HELPER: &str = r#"function __phorj_regex_repeat_divergent($b) {
    $n = strlen($b); $i = 0; $last = null; $before = [true, false];
    $open = fn($cap, $look) => [$cap, $look, false, 1, false, false, true, false, 0, false];
    $add = function (&$g, $p) {
        $g[6] = $g[6] && $p[1]; $g[7] = $g[7] || $p[2]; $g[2] = $g[2] || $p[3]; $g[8]++; $g[9] = $p[4];
    };
    $groups = [$open(false, false)];
    while ($i < $n) {
        $c = $b[$i]; $top = count($groups) - 1;
        if (preg_match('/\G(?:[*+?]|\{(\d+)(?:(,)(\d*))?\})/', $b, $q, 0, $i) === 1) {
            if ($last === null) { return null; }
            if ($last[0] === 'anchor') { return 'a quantifier on an anchor (`^*`, `\\b?` — PCRE refuses the pattern; put the anchor in a group or drop the quantifier)'; }
            if ($last[0] === 'quantified') { return 'a quantifier on another quantifier (`a**`, `a{2}{3}` — PCRE refuses the pattern; put the first one in a group)'; }
            $min = $q[1] ?? ''; $max = isset($q[2]) ? $q[3] : $min;
            $minZero = $c === '{' ? trim($min, '0') === '' : $c !== '+';
            $unbounded = $c === '{' ? $max === '' : $c !== '?';
            $maxZero = $c === '{' && $max !== '' && trim($max, '0') === '';
            $i += strlen($q[0]);
            $mark = $i < $n ? $b[$i] : ''; $lazy = $mark === '?';
            if ($lazy || $mark === '+') { $i++; }
            [$kind, $empty, $first, $caps, $sole] = $last;
            if ($unbounded && $empty && $caps) { return 'a repeated group that can match the empty string and holds a capture (`(a?)+` — the capture keeps a different turn under PCRE; make each turn match at least one character)'; }
            if ($unbounded && $empty && $first) { return 'a repeated group that prefers the empty string to another match (`(?:a??)+`, `(?:b?|c)*` — the repeat stops at a different place under PCRE; make each turn match at least one character)'; }
            if ($maxZero && $kind === 'group') { return 'a group repeated zero times (`(a){0}`; remove the group)'; }
            if ($unbounded && $minZero && $caps && $sole) { return 'a repeated group whose whole body is one lazy repeat (`(a+?)*` — `fancy-regex` stops after one turn; write `(a)*`)'; }
            $empty = $empty || $minZero;
            $last = ['quantified', $empty, $empty && ($first || $lazy), $caps, $lazy && $unbounded];
            [$groups[$top][6], $groups[$top][7]] = $before; $groups[$top][8]--;
            $add($groups[$top], $last);
            continue;
        }
        $piece = ['atom', false, false, false, false];
        if ($c === '\\') {
            $x = $i + 1 < $n ? $b[$i + 1] : ''; $y = $i + 2 < $n ? $b[$i + 2] : ''; $i += 2; $end = '';
            if ($y === '{' && $x !== '' && strpos('xopPgk', $x) !== false) { $end = '}'; }
            elseif ($y === '<' && ($x === 'g' || $x === 'k')) { $end = '>'; }
            elseif ($y === "'" && ($x === 'g' || $x === 'k')) { $end = "'"; }
            if ($end !== '' && ($close = strpos($b, $end, $i + 1)) !== false) { $i = $close + 1; }
            if ($x !== '' && strpos('bBAzZGK', $x) !== false) { $piece = ['anchor', true, false, false, false]; }
            elseif ($x !== '' && strpos('123456789gk', $x) !== false) {
                $piece[1] = true;
                if ($x !== 'g' && $x !== 'k') { $i += strspn($b, '0123456789', $i); }
            }
        } elseif ($c === '[') {
            $i++;
            if ($i < $n && $b[$i] === '^') { $i++; }
            if ($i < $n && $b[$i] === ']') { $i++; }
            while ($i < $n && $b[$i] !== ']') { $i += $b[$i] === '\\' ? 2 : 1; }
            $i = min($i + 1, $n);
        } elseif ($c === '^' || $c === '$') {
            $i++; $piece = ['anchor', true, false, false, false];
        } elseif ($c === '(') {
            $last = null;
            if (preg_match('/\G\((?!\?)/', $b, $m, 0, $i) === 1) { $groups[] = $open(true, false); $i++; }
            elseif (preg_match('/\G\(\?<?[=!]/', $b, $m, 0, $i) === 1) { $groups[] = $open(false, true); $i += strlen($m[0]); }
            elseif (preg_match('/\G\(\?P?<[^>]*(?:>|\z)/', $b, $m, 0, $i) === 1) { $groups[] = $open(true, false); $i += strlen($m[0]); }
            elseif (preg_match('/\G\(\?\([^)]*(?:\)|\z)/', $b, $m, 0, $i) === 1) { $groups[] = $open(false, false); $i += strlen($m[0]); }
            elseif (preg_match('/\G\(\?>/', $b, $m, 0, $i) === 1) { $groups[] = $open(false, false); $i += 3; }
            else {
                $flags = strspn($b, '-abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ', $i + 2);
                if (strpos(substr($b, $i + 2, $flags), 'x') !== false) { return null; }
                $i += 2 + $flags;
                if ($i >= $n || $b[$i] !== ')') { $groups[] = $open(false, false); }
                $i++;
            }
            continue;
        } elseif ($c === '|') {
            $g = &$groups[$top];
            $g[4] = $g[4] || $g[6]; $g[5] = $g[5] || $g[6]; $g[3]++; $g[6] = true; $g[7] = false;
            unset($g); $i++; $last = null;
            continue;
        } elseif ($c === ')' && $top > 0) {
            $i++; $g = array_pop($groups); $top--;
            $piece = [
                'group', $g[4] || $g[6] || $g[1], !$g[1] && ($g[5] || ($g[6] && $g[7])), $g[2] || $g[0],
                $g[3] === 1 && $g[8] === 1 && $g[9],
            ];
        } else {
            $i++;
        }
        $before = [$groups[$top][6], $groups[$top][7]];
        $add($groups[$top], $piece);
        $last = $piece;
    }
    return null;
}"#;
