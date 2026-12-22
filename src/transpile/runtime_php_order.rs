//! The PHP runtime helpers that order values (DEC-826): `__phorj_order` and what is built on it, the
//! twins of `native::list_order` and `value::compare_ord`.
//!
//! `$d` says where the decimals are, since PHP carries one as a string: `true` for a decimal, a list for
//! a tuple (one entry a position), `false` for anything that compares by its own type. The checker
//! decides it (`checker::order_witness`).

use super::*;

/// -1, 0 or 1. `$t` makes the order total, for a sort: a NaN after every other float and equal to
/// another NaN. Without it a NaN on either side gives 1 both ways, as `<=>` does.
const ORDER: &str = r#"function __phorj_order($a, $b, $d, $t = false) {
    if (is_array($a)) {
        foreach ($a as $i => $x) {
            $c = __phorj_order($x, $b[$i], is_array($d) ? $d[$i] : $d, $t);
            if ($c !== 0) { return $c; }
        }
        return 0;
    }
    if ($d === true) { return __phorj_dec_cmp($a, $b); }
    if (is_string($a)) { return strcmp($a, $b); }
    if ($t && is_float($a) && (is_nan($a) || is_nan($b))) { return is_nan($a) <=> is_nan($b); }
    return $a <=> $b;
}"#;

/// What an ordering operator compares with 0: `__phorj_order`, or NaN when the first position that is
/// not equal holds one, so `<`, `>`, `<=` and `>=` are all false and `<=>` is 1, as on the native legs.
const ORDERED: &str = r#"function __phorj_ordered($a, $b, $d) {
    if (is_array($a)) {
        foreach ($a as $i => $x) {
            $c = __phorj_ordered($x, $b[$i], is_array($d) ? $d[$i] : $d);
            if ($c !== 0) { return $c; }
        }
        return 0;
    }
    if (is_float($a) && (is_nan($a) || is_nan($b))) { return NAN; }
    return __phorj_order($a, $b, $d);
}"#;

/// Over a COPY (Phorj lists are immutable). `usort` is stable on PHP 8.0+, as `stable_order` is.
const SORT: &str = r#"function __phorj_sort($xs, $d = false) {
    usort($xs, function($a, $b) use ($d) { return __phorj_order($a, $b, $d, true); });
    return $xs;
}"#;

/// Each key once, in list order, before anything is compared.
const SORT_BY: &str = r#"function __phorj_sort_by($xs, $f, $d = false) {
    $ks = [];
    foreach ($xs as $x) { $ks[] = $f($x); }
    $is = array_keys($ks);
    usort($is, function($i, $j) use ($ks, $d) { return __phorj_order($ks[$i], $ks[$j], $d, true); });
    $ys = [];
    foreach ($is as $i) { $ys[] = $xs[$i]; }
    return $ys;
}"#;

/// `native::list_order::stable_order` step for step (DEC-603): the comparator is the program's, so it may
/// print, or be no order at all, and then PHP's own `usort` asks about other pairs and gives another
/// list. The two sorts above keep `usort`: they compare with a total order nobody can observe.
const SORT_WITH: &str = r#"function __phorj_sort_with($xs, $cmp) {
    $n = count($xs);
    $runs = [];
    for ($start = 0; $start < $n; $start = $end) {
        $end = $start + 1;
        if ($end < $n && $cmp($xs[$start], $xs[$end]) > 0) {
            while ($end + 1 < $n && $cmp($xs[$end], $xs[$end + 1]) > 0) { $end++; }
            $end++;
            for ($i = $start, $j = $end - 1; $i < $j; $i++, $j--) { [$xs[$i], $xs[$j]] = [$xs[$j], $xs[$i]]; }
        } elseif ($end < $n) {
            $end++;
            while ($end < $n && $cmp($xs[$end - 1], $xs[$end]) <= 0) { $end++; }
        }
        for (; $end < $n && $end < $start + 16; $end++) {
            for ($j = $end; $j > $start && $cmp($xs[$j - 1], $xs[$j]) > 0; $j--) { [$xs[$j - 1], $xs[$j]] = [$xs[$j], $xs[$j - 1]]; }
        }
        $runs[] = [$start, $end];
    }
    while (count($runs) > 1) {
        $ys = [];
        $merged = [];
        foreach (array_chunk($runs, 2) as $pair) {
            [$i, $mid] = $pair[0];
            $j = $mid;
            $hi = $pair[1][1] ?? $mid;
            $merged[] = [$i, $hi];
            if ($hi > $mid && $cmp($xs[$mid - 1], $xs[$mid]) > 0) {
                while ($i < $mid && $j < $hi) { $ys[] = $cmp($xs[$i], $xs[$j]) > 0 ? $xs[$j++] : $xs[$i++]; }
            }
            while ($i < $mid) { $ys[] = $xs[$i++]; }
            while ($j < $hi) { $ys[] = $xs[$j++]; }
        }
        $xs = $ys;
        $runs = $merged;
    }
    return $xs;
}"#;

/// The first of equals, `null` for an empty list.
const MIN: &str = r#"function __phorj_min($xs, $d = false) {
    if (!count($xs)) { return null; }
    $m = $xs[0];
    foreach ($xs as $x) { if (__phorj_order($x, $m, $d) < 0) { $m = $x; } }
    return $m;
}"#;

const MAX: &str = r#"function __phorj_max($xs, $d = false) {
    if (!count($xs)) { return null; }
    $m = $xs[0];
    foreach ($xs as $x) { if (__phorj_order($x, $m, $d) > 0) { $m = $x; } }
    return $m;
}"#;

/// The ELEMENT whose key is least or greatest, the first of equals; one key call per element.
const MIN_BY: &str = r#"function __phorj_min_by($xs, $f, $d = false) {
    $best = null; $bk = null; $has = false;
    foreach ($xs as $x) {
        $k = $f($x);
        if (!$has || __phorj_order($k, $bk, $d) < 0) { $best = $x; $bk = $k; $has = true; }
    }
    return $best;
}"#;

const MAX_BY: &str = r#"function __phorj_max_by($xs, $f, $d = false) {
    $best = null; $bk = null; $has = false;
    foreach ($xs as $x) {
        $k = $f($x);
        if (!$has || __phorj_order($k, $bk, $d) > 0) { $best = $x; $bk = $k; $has = true; }
    }
    return $best;
}"#;

impl Transpiler {
    pub(super) fn emit_order_helpers(&mut self) {
        // The comparator is the program's: `__phorj_order` is not part of it.
        if self.gates.uses_list_sort_with {
            for l in SORT_WITH.lines() {
                self.line(l);
            }
        }
        let g = &self.gates;
        let helpers = [
            (g.uses_ordered, ORDERED),
            (g.uses_list_sort, SORT),
            (g.uses_list_sort_by, SORT_BY),
            (g.uses_list_min, MIN),
            (g.uses_list_max, MAX),
            (g.uses_list_min_by, MIN_BY),
            (g.uses_list_max_by, MAX_BY),
        ];
        let used: Vec<&str> = helpers.iter().filter(|h| h.0).map(|h| h.1).collect();
        if used.is_empty() {
            return;
        }
        for l in ORDER.lines().chain(used.iter().flat_map(|h| h.lines())) {
            self.line(l);
        }
    }

    /// The comparison call `checker::order_witness` puts under an ordering operator.
    pub(super) fn emit_ordered_call(&mut self, args: &[Expr]) -> Result<String, String> {
        self.gates.uses_ordered = true;
        let bs = if self.namespaced { "\\" } else { "" };
        Ok(format!("{bs}__phorj_ordered({})", self.emit_args(args)?))
    }
}
