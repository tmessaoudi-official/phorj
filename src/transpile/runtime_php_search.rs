//! The list value searches (`List.contains` / `indexOf` / `lastIndexOf` / `unique` / `difference` /
//! `intersection`, `Map.containsValue`) and their PHP helpers (LIST-CONTAINS-INSTANCES).
//!
//! Every one of them compares with Phorj's value equality (`Value::eq_val`). PHP's strict
//! `in_array`/`array_search` agrees with it on strings, ints, floats and bools, but not elsewhere:
//! `===` on two instances is IDENTITY (`[new Pt(1)]` did not contain `new Pt(1)`), on two decimals it
//! is scale-sensitive (`"1.50"` is not `"1.5"`), on two maps it is order-sensitive, and it finds a
//! closure that `eq_val` says equals nothing. So the comparison is chosen from the operands' static
//! kinds, by the rule `emit_eq` applies to `==` (`runtime_php_eq.rs`), and passed to the helpers as `$m`:
//! - `0` (strict): a `string` on either side, or scalars on both: PHP's strict search, unchanged;
//! - `1` (structural): anything else, an unresolved kind included: `__phorj_eq`, with the places that hold
//!   a `decimal` (`eq_shape.rs`) as `$k`.

use super::eq_shape::EqShape;
use super::*;
use crate::native::NativeFn;
use crate::token::Span;

/// `$m` = 0: PHP's strict search; 1: `__phorj_eq` with `$k`. Returns the KEY of the first match (an int
/// for a list, the key for a map), or `false`.
const SEARCH: &str = r#"function __phorj_search($v, $xs, $m, $k = 0) {
    if ($m === 0) { return array_search($v, $xs, true); }
    foreach ($xs as $i => $x) {
        if (__phorj_eq($x, $v, $k)) { return $i; }
    }
    return false;
}"#;

impl Transpiler {
    /// A native call's PHP text. The value searches take their comparison from the operands' kinds;
    /// with the strict comparison, and for every other native, it is the native's own `php` text.
    /// `span`: the call's.
    pub(super) fn native_php(
        &mut self,
        nat: &NativeFn,
        (args, span): (&[Expr], Span),
        argv: &[String],
    ) -> String {
        if let Some(php) = self.typed_keys_php(nat, args, argv) {
            return php;
        }
        let kinds = match (nat.module, nat.name) {
            ("Core.Runtime", "exit") => {
                let code = argv.first().map_or("0", String::as_str);
                return format!("exit({})", self.exit_code_php(format!("(int) {code}")));
            }
            ("Core.List", "contains" | "indexOf" | "lastIndexOf") => {
                vec![
                    self.held_kind(args.first(), false),
                    self.arg_kind(args.get(1)),
                ]
            }
            ("Core.List", "unique") => vec![self.held_kind(args.first(), false)],
            ("Core.List", "difference" | "intersection") => vec![
                self.held_kind(args.first(), false),
                self.held_kind(args.get(1), false),
            ],
            ("Core.Map", "containsValue") => {
                vec![
                    self.held_kind(args.first(), true),
                    self.arg_kind(args.get(1)),
                ]
            }
            _ => return (nat.php)(argv),
        };
        let scalar = |k: &OpKind| matches!(k, OpKind::Int | OpKind::Float | OpKind::Bool);
        if kinds.contains(&OpKind::Str) || kinds.iter().all(scalar) {
            return (nat.php)(argv);
        }
        self.gates.uses_eq = true;
        let places = kinds.iter().map(EqShape::of_kind);
        let places = places.fold(self.equal_shape(span), EqShape::or);
        // One argument more than the native takes: what the caller of this code says they hold.
        let m = match argv.get(nat.params.len()) {
            Some(told) => format!("1, {}", self.told_shape(told)),
            None => format!("1{}", self.eq_places_arg(&places)),
        };
        let a = |i: usize| argv.get(i).map(String::as_str).unwrap_or("");
        match nat.name {
            "contains" | "containsValue" => {
                self.gates.uses_list_search = true;
                format!("__phorj_search({}, {}, {m}) !== false", a(1), a(0))
            }
            "indexOf" => format!("__phorj_index_of({}, {}, {m})", a(0), a(1)),
            "lastIndexOf" => format!("__phorj_last_index_of({}, {}, {m})", a(0), a(1)),
            "unique" => format!("__phorj_unique({}, {m})", a(0)),
            "difference" => format!("__phorj_list_difference({}, {}, {m})", a(0), a(1)),
            _ => format!("__phorj_list_intersection({}, {}, {m})", a(0), a(1)),
        }
    }

    fn arg_kind(&self, e: Option<&Expr>) -> OpKind {
        e.map_or(OpKind::Other, |e| self.expr_kind(e))
    }

    /// The kind of what a list (or, with `map`, a map's values) holds; `Other` when unresolved, which
    /// takes the structural comparison.
    fn held_kind(&self, e: Option<&Expr>, map: bool) -> OpKind {
        match (self.arg_kind(e), map) {
            (OpKind::List(k), false) | (OpKind::Map(_, k), true) => *k,
            _ => OpKind::Other,
        }
    }

    /// Emit `__phorj_search` and the list helpers built on it (called from `emit_runtime_helpers`).
    pub(super) fn emit_search_helpers(&mut self) {
        let g = &self.gates;
        let users = [
            g.uses_list_unique,
            g.uses_list_difference,
            g.uses_list_intersection,
            g.uses_list_index_of,
            g.uses_list_last_index_of,
        ];
        if !(g.uses_list_search || users.contains(&true)) {
            return;
        }
        for l in SEARCH.lines() {
            self.line(l);
        }
        // First-occurrence-order dedupe (NOT `array_unique`, which stringifies).
        let bodies = [
            (
                users[0],
                "function __phorj_unique($xs, $m = 0, $k = 0) {",
                "foreach ($xs as $x) { if (__phorj_search($x, $out, $m, $k) === false) { $out[] = $x; } }",
            ),
            // a's elements NOT in b / ALSO in b, keeping a's order and duplicates (NOT `array_diff`,
            // which string-compares).
            (
                users[1],
                "function __phorj_list_difference($a, $b, $m = 0, $k = 0) {",
                "foreach ($a as $x) { if (__phorj_search($x, $b, $m, $k) === false) { $out[] = $x; } }",
            ),
            (
                users[2],
                "function __phorj_list_intersection($a, $b, $m = 0, $k = 0) {",
                "foreach ($a as $x) { if (__phorj_search($x, $b, $m, $k) !== false) { $out[] = $x; } }",
            ),
        ];
        for (on, head, body) in bodies {
            if on {
                self.line(head);
                self.indent += 1;
                self.line("$out = [];");
                self.line(body);
                self.line("return $out;");
                self.indent -= 1;
                self.line("}");
            }
        }
        // The first / last matching index, `null` (the `int?` return) for none; `array_reverse` keeps
        // the keys, so the last match's key is its index.
        let index = [
            (
                users[3],
                "function __phorj_index_of($xs, $needle, $m = 0, $k = 0) {",
                "$xs",
            ),
            (
                users[4],
                "function __phorj_last_index_of($xs, $needle, $m = 0, $k = 0) {",
                "array_reverse($xs, true)",
            ),
        ];
        for (on, head, xs) in index {
            if on {
                self.line(head);
                self.indent += 1;
                self.line(&format!("$i = __phorj_search($needle, {xs}, $m, $k);"));
                self.line("return $i === false ? null : $i;");
                self.indent -= 1;
                self.line("}");
            }
        }
    }
}
