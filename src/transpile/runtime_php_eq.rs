//! `==` / `!=` emission and its PHP runtime helper `__phorj_eq` (DEC-557).
//!
//! PHP's loose `==` juggles numeric strings (`"10" == "10.0"` is `true`), while Phorj's `==` on a
//! `string` is exact byte equality (`Value::eq_val`, `src/value/core_impl.rs`) — so a bare `==` in the
//! transpiled PHP made the PHP leg disagree with the VM and the tree-walker (Invariant 1) on any two
//! numeric-looking strings, silently (Invariant 14, tier 3).
//!
//! The emission is chosen from the operands' statically resolved [`OpKind`]s, in this order:
//! 0. **Both sides typed `decimal` or `decimal?`** → `__phorj_dec_cmp(l, r) === 0` (DEC-631): an exact
//!    `bccomp`, since loose `==` reads two numeric strings as floats (`emit_dec_cmp`, which also serves
//!    `< <= > >=` with a decimal operand).
//! 1. **Either side a `string`** → PHP `===` / `!==`. PHP turns an integer-like map KEY into an int, but
//!    every place that reads one turns it back (`runtime_php_keys.rs`), so `10` is no `"10"` here
//!    (DEC-672).
//! 2. **Both sides `int`/`float`/`bool`** → `===` / `!==`. Native equality has no cross-type scalar case
//!    (`Int(1) == Float(1.0)` is `false`, and a union `int | float` can hold either), so PHP's loose
//!    `1 == 1.0` / `1 == true` would disagree; `===` keeps NaN unequal and `-0.0 == 0.0` equal.
//! 3. **Anything else** (lists, maps, tuples, class and enum instances, optionals, and `Other`, the bare
//!    type parameter of an erased generic body or an unresolved read) → `__phorj_eq`, which mirrors
//!    `eq_val` structurally: two strings exactly, a `null` only to `null`,
//!    a closure to nothing (`eq_val` says `false` even for `f == f`), scalars strictly, maps
//!    order-independently, instances field by field with a cycle guard. It is told where the operands
//!    hold a `decimal`, a PHP *string* whose equality is numeric (`1.50d == 1.5d`), and compares those
//!    places with `__phorj_dec_cmp` (`eq_shape.rs`). Inside an erased generic BODY the caller, or the
//!    instance, says what a bare `T` is (`equal_told.rs`); what nothing can say is refused (DEC-913).

use super::eq_shape::EqShape;
use super::equal_told::ASK_INSTANCE;
use super::*;

/// The helper body, emitted through `self.line` at the runtime block's indentation. `$seen` makes the
/// instance walk cycle-safe like `eq_val`'s visited-pair set, and it is KEPT until the outermost call
/// returns: a pair already visited is either in progress (a cycle) or proven equal, and any unequal pair
/// makes the whole comparison false, so a shared-instance DAG is walked once, not once per path.
const HELPER: &str = r#"function __phorj_eq($a, $b) {
    static $seen = [];
    static $depth = 0;
    $depth++;
    try {
        if ($a === null || $b === null) { return $a === $b; }
        if (is_string($a) || is_string($b)) { return $a === $b; }
        if ($a instanceof \Closure || $b instanceof \Closure) { return false; }
        if (is_array($a) && is_array($b)) {
            if (count($a) !== count($b)) { return false; }
            foreach ($a as $i => $v) {
                if (!array_key_exists($i, $b) || !__phorj_eq($v, $b[$i])) { return false; }
            }
            return true;
        }
        if (is_object($a) && is_object($b)) {
            if (get_class($a) !== get_class($b)) { return false; }
            $pair = spl_object_id($a) . ':' . spl_object_id($b);
            if (isset($seen[$pair])) { return true; }
            $seen[$pair] = true;
            return __phorj_eq(__phorj_own_fields($a), __phorj_own_fields($b));
        }
        return $a === $b;
    } finally {
        if (--$depth === 0) { $seen = []; }
    }
}"#;

/// What [`HELPER`] becomes in a program that compares a decimal somewhere: `$k` says where they are
/// (`eq_shape.rs`), and `$l` where they are in `$b`, which an instance may hold elsewhere than `$a`.
const DECIMAL_EDITS: [(&str, &str); 4] = [
    ("__phorj_eq($a, $b) {\n", "__phorj_eq($a, $b, $k = 0, $l = null) {\n    $l ??= $k;\n"),
    (
        "        if (is_string($a) || is_string($b)) { return $a === $b; }\n",
        "        if (is_string($a) || is_string($b)) { return __phorj_eq_text($a, $b, $k, $l); }\n",
    ),
    (
        "__phorj_eq($v, $b[$i])",
        "__phorj_eq($v, $b[$i], $k['t'][$i] ?? $k['e'] ?? 0, $l['t'][$i] ?? $l['e'] ?? 0)",
    ),
    (
        "return __phorj_eq(__phorj_own_fields($a), __phorj_own_fields($b));",
        "return __phorj_eq(__phorj_own_fields($a), __phorj_own_fields($b), __phorj_eq_places($a, get_class($a), $k), __phorj_eq_places($b, get_class($b), $l));",
    ),
];

/// What it becomes in a program that has sets: two are equal when they hold the same elements.
const SET_EDIT: (&str, &str) = (
    "        if (is_object($a) && is_object($b)) {\n",
    "        if ($a instanceof __PhorjSet && $b instanceof __PhorjSet) { return $a->equals($b); }\n        if (is_object($a) && is_object($b)) {\n",
);

/// `__phorj_eq_places`: where the fields `$o` of a `$class` hold decimals, its type arguments taken
/// from `$k`, the shape the object is compared with, or from the instance itself (`equal_told.rs`): an
/// interface says nothing of them.
///
/// `__phorj_eq_text`: two values, one of them a PHP string. At each place one is a decimal (`d`), bytes
/// (`b`), may be a decimal (`1`, `a`) or is said to be neither (`0`): two said to differ are not equal. An int
/// equals a decimal of its value (`Value::eq_val`).
const PLACES: &str = r#"function __phorj_eq_text($a, $b, $k, $l) {
    [$k, $l] = [is_array($k) ? ($k['s'] ?? 0) : ($k ?: 0), is_array($l) ? ($l['s'] ?? 0) : ($l ?: 0)];
    if (is_int($a) || is_int($b)) {
        [$n, $d, $at] = is_int($a) ? [$a, $b, $l] : [$b, $a, $k];
        return ($at === 1 || $at === 'd' || $at === 'a') && __phorj_is_dec($d) && __phorj_dec_cmp((string)$n, $d) === 0;
    }
    $may = [1, 'a'];
    if ($k !== $l && !in_array($k, $may, true) && !in_array($l, $may, true)) { return false; }
    $dec = $k !== 0 && $k !== 'b' && $l !== 0 && $l !== 'b' && __phorj_is_dec($a) && __phorj_is_dec($b);
    return $dec ? __phorj_dec_cmp($a, $b) === 0 : $a === $b;
}
function __phorj_eq_places($v, $class, $k) {
    $of = __phorj_eq_fields()[$class] ?? [];
    $t = [];
    foreach ($of === [] ? [] : __phorj_own_fields($v) as $n => $_) {
        $j = strrpos($n, chr(0));
        $s = $of[$j === false ? $n : substr($n, $j + 1)] ?? 0;
        if ($s !== 0) { $t[$n] = __phorj_eq_bind($s, $k); }
    }
    return ['t' => $t];
}
function __phorj_is_dec($v) { return is_string($v) && preg_match('/^-?\d+(\.\d+)?$/D', $v) === 1; }
function __phorj_eq_bind($s, $k) {
    if (!is_array($s)) { return $s; }
    if (isset($s['p'])) { return $k['g'][$s['p']] ?? 0; }
    foreach ($s as $x => $v) { $s[$x] = __phorj_eq_bind($v, $k); }
    return $s;
}"#;

/// The fields of `$o` that the source declares, by their `(array)` keys: not the transpiler's
/// initializer guard, not what a type parameter's values are (`checker::order_witness`, `key_witness`), and not
/// what PHP's own `Exception` keeps in a class that implements `Error` (its trace holds the arguments
/// of every pending call).
const OWN_FIELDS: &str = r#"function __phorj_own_fields($o) {
    $own = [];
    foreach ((array)$o as $k => $v) {
        $k = (string)$k;
        if (str_contains($k, '__phorj_ctorinited_') || str_contains($k, '__phorj_ord_') || str_contains($k, '__phorj_key_') || str_contains($k, '__phorj_dump_') || str_contains($k, '__phorj_same_')) { continue; }
        if (str_ends_with($k, '__phorj_from')) { $items = substr($k, 0, -12) . 'items'; $from = $v; continue; }
        $j = strrpos($k, chr(0));
        if ($j !== false && $o instanceof \Throwable) {
            $by = substr($k, 1, $j - 1);
            $of = $by === '*' ? (new \ReflectionProperty($o, substr($k, $j + 1)))->getDeclaringClass() : new \ReflectionClass($by);
            if ($of->isInternal()) { continue; }
        }
        $own[$k] = $v;
    }
    if (isset($items)) { $own[$items] = array_slice($own[$items], $from); }
    return $own;
}"#;

/// `__phorj_dec_cmp($a, $b)`: -1, 0 or 1, exact at the larger of the two scales (DEC-631).
/// A `null` side (a `decimal?` under `==`) compares equal only to `null`; ordering never sees one.
const DEC_CMP: &str = r#"function __phorj_dec_cmp($a, $b) {
    if ($a === null || $b === null) { return $a === $b ? 0 : 1; }
    $pa = strpos($a, '.');
    $pb = strpos($b, '.');
    $s = max($pa === false ? 0 : strlen($a) - $pa - 1, $pb === false ? 0 : strlen($b) - $pb - 1);
    return bccomp($a, $b, $s);
}"#;

impl Transpiler {
    /// Emit the `__phorj_eq` helper (called from `emit_runtime_helpers` under `uses_eq`).
    pub(super) fn emit_eq_helper(&mut self) {
        let decimals = self.eq_knows_decimals();
        let mut helper = HELPER.to_string();
        for (plain, decimal) in DECIMAL_EDITS.iter().filter(|_| decimals) {
            helper = helper.replacen(plain, decimal, 1);
        }
        if self.gates.uses_set {
            helper = helper.replacen(SET_EDIT.0, SET_EDIT.1, 1);
        }
        for l in helper.lines() {
            self.line(l);
        }
        if decimals {
            self.gates.uses_dec_cmp = true;
            let mut places = PLACES.to_string();
            if !self.equal_held.is_empty() {
                self.gates.uses_shapes = true;
                let first = "    $t = [];\n";
                places = places.replacen(first, &format!("{ASK_INSTANCE}{first}"), 1);
                let held = self.kept_rows(&self.equal_held);
                self.line(&format!(
                    "function __phorj_eq_held() {{ static $h = [{held}]; return $h; }}"
                ));
            }
            for l in places.lines() {
                self.line(l);
            }
            let rows = self.eq_fields_php();
            self.line(&format!(
                "function __phorj_eq_fields() {{ static $f = [{rows}]; return $f; }}"
            ));
        }
    }

    /// Emit `__phorj_own_fields`, which `__phorj_eq` and `Debug.dump` read an object with.
    pub(super) fn emit_own_fields_helper(&mut self) {
        for l in OWN_FIELDS.lines() {
            self.line(l);
        }
    }

    /// Emit `__phorj_dec_cmp` (under `uses_dec_cmp`): `bccomp` at the larger operand scale, so two
    /// decimals compare exactly instead of as floats (DEC-631). Self-contained: it does not lean on the
    /// arithmetic helpers' `__phorj_dec_scale`.
    pub(super) fn emit_dec_cmp_helper(&mut self) {
        for l in DEC_CMP.lines() {
            self.line(l);
        }
    }

    /// A decimal comparison: `== !=` when both operands are decimals, `< <= > >=` when either is
    /// (an int operand is stringified, as the arithmetic helpers do). `None` leaves the other paths.
    pub(super) fn emit_dec_cmp(
        &mut self,
        op: &BinaryOp,
        lhs: &Expr,
        rhs: &Expr,
        l: &str,
        r: &str,
    ) -> Option<String> {
        let (lk, rk) = (self.operand_kind(lhs), self.operand_kind(rhs));
        let (is_l, is_r) = (lk == OpKind::Decimal, rk == OpKind::Decimal);
        let sym = match op {
            BinaryOp::Eq if is_l && is_r => "===",
            BinaryOp::NotEq if is_l && is_r => "!==",
            BinaryOp::Lt if is_l || is_r => "<",
            BinaryOp::Le if is_l || is_r => "<=",
            BinaryOp::Gt if is_l || is_r => ">",
            BinaryOp::Ge if is_l || is_r => ">=",
            _ => return None,
        };
        let side = |dec: bool, code: &str| {
            if dec {
                code.to_string()
            } else {
                format!("(string)({code})")
            }
        };
        self.gates.uses_dec_cmp = true;
        let bs = if self.namespaced { "\\" } else { "" };
        Some(format!(
            "({bs}__phorj_dec_cmp({}, {}) {sym} 0)",
            side(is_l, l),
            side(is_r, r)
        ))
    }

    /// The argument that tells `__phorj_eq` where the operands hold decimals; none when they hold none.
    pub(super) fn eq_places_arg(&mut self, places: &EqShape) -> String {
        if !places.has_decimal() {
            return String::new();
        }
        self.gates.uses_eq_shapes = true;
        format!(", {}", self.eq_shape_php(places))
    }

    /// The PHP text for `e`, `lhs == rhs` or `lhs != rhs`, given the already-emitted operand code.
    pub(super) fn emit_eq(
        &mut self,
        e: &Expr,
        (lhs, rhs): (&Expr, &Expr),
        l: String,
        r: String,
    ) -> String {
        let (negate, proved) = match e {
            Expr::Binary { op, span, .. } => (*op == BinaryOp::NotEq, self.equal_shape(*span)),
            _ => (false, EqShape::default()),
        };
        let (lk, rk) = (self.expr_kind(lhs), self.expr_kind(rhs));
        let scalar = |k: &OpKind| matches!(k, OpKind::Int | OpKind::Float | OpKind::Bool);
        let places = EqShape::of_kind(&lk).or(EqShape::of_kind(&rk)).or(proved);
        let op = (lk == OpKind::Str || rk == OpKind::Str || (scalar(&lk) && scalar(&rk)))
            .then_some(if negate { "!==" } else { "===" });
        let (pl, pr) = (
            Self::paren_if_compound(lhs, l.clone()),
            Self::paren_if_compound(rhs, r.clone()),
        );
        match op {
            Some(op) => format!("{pl} {op} {pr}"),
            None => {
                self.gates.uses_eq = true;
                let bs = if self.namespaced { "\\" } else { "" };
                let bang = if negate { "!" } else { "" };
                let k = self.eq_places_arg(&places);
                format!("{bang}{bs}__phorj_eq({l}, {r}{k})")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// An edit whose text is not there exactly once would leave a decimal compared as a string.
    #[test]
    fn every_decimal_edit_applies_once() {
        for (plain, _) in super::DECIMAL_EDITS.into_iter().chain([super::SET_EDIT]) {
            assert_eq!(super::HELPER.matches(plain).count(), 1, "{plain}");
        }
    }

    /// The helper skips the lowering's initializer guard by its prefix (DEC-674 (a)): the literal in
    /// the PHP text must stay `ast::CTOR_GUARD_PREFIX`.
    #[test]
    fn the_fields_helper_skips_the_initializer_guard() {
        assert!(super::OWN_FIELDS.contains(&format!("'{}'", crate::ast::CTOR_GUARD_PREFIX)));
        assert!(super::OWN_FIELDS.contains(&format!("'{}'", crate::checker::WITNESS_PREFIX)));
        assert!(super::OWN_FIELDS.contains(&format!("'{}'", crate::checker::KEY_PREFIX)));
        assert!(super::OWN_FIELDS.contains(&format!("'{}'", crate::checker::DUMP_PREFIX)));
        let equal = crate::checker::equal::EQUAL_PREFIX;
        assert!(super::OWN_FIELDS.contains(&format!("'{equal}'")));
        let from = crate::ast::ITEMS_FROM_FIELD;
        assert!(super::OWN_FIELDS.contains(&format!(
            "'{from}')) {{ $items = substr($k, 0, -{})",
            from.len()
        )));
    }
}
