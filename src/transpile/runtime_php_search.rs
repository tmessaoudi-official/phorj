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
//! - `1` (loose): a kind holding a `decimal` anywhere: PHP's `==`, as for `==` on such a kind;
//! - `2` (structural): anything else, an unresolved kind included: `__phorj_eq`.
//!
//! The residuals are `==`'s own (KNOWN_ISSUES): a value mixing `string` and `decimal` compares loosely,
//! a `decimal` inside an erased generic body compares by scale (DEC-557), and PHP's loose `==` reads
//! two decimals as floats, so two that differ past ~15 significant digits compare equal
//! (DECIMAL-EQ-PRECISION).

use super::*;
use crate::native::NativeFn;

/// `$m` = 0: PHP's strict search; 1: `==`; 2: `__phorj_eq`. Returns the KEY of the first match (an int
/// for a list, the key for a map), or `false`.
const SEARCH: &str = r#"function __phorj_search($v, $xs, $m) {
    if ($m === 0) { return array_search($v, $xs, true); }
    foreach ($xs as $k => $x) {
        if ($m === 1 ? $x == $v : __phorj_eq($x, $v)) { return $k; }
    }
    return false;
}"#;

impl Transpiler {
    /// A native call's PHP text. The value searches take their comparison from the operands' kinds;
    /// with the strict comparison, and for every other native, it is the native's own `php` text.
    pub(super) fn native_php(&mut self, nat: &NativeFn, args: &[Expr], argv: &[String]) -> String {
        if let Some(php) = self.string_keys_php(nat, args, argv) {
            return php;
        }
        if let Some(php) = self.decimal_order_php(nat, args, argv) {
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
        let m = self.search_mode(&kinds);
        if m == 0 {
            return (nat.php)(argv);
        }
        if m == 2 {
            self.gates.uses_eq = true;
        }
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

    /// The comparison mode for operands of these kinds (see the module doc).
    fn search_mode(&self, kinds: &[OpKind]) -> u8 {
        let scalar = |k: &OpKind| matches!(k, OpKind::Int | OpKind::Float | OpKind::Bool);
        if kinds
            .iter()
            .any(|k| self.kind_has_decimal(k, &mut Vec::new()))
        {
            1
        } else if kinds.contains(&OpKind::Str) || kinds.iter().all(scalar) {
            0
        } else {
            2
        }
    }

    /// R9-AE-7: PHP turns an integer-like string array key (`"1"`, `"-5"`) into an int, so a
    /// `Map<string, V>`'s keys come back as ints from `array_keys`. When the key kind is known to be
    /// `string`, hand them back as strings, as the native legs do. An unresolved (erased generic) key
    /// kind keeps the bare form: that residual is disclosed in KNOWN_ISSUES.
    fn string_keys_php(&self, nat: &NativeFn, args: &[Expr], argv: &[String]) -> Option<String> {
        if nat.module != "Core.Map" || !matches!(nat.name, "keys" | "entries") {
            return None;
        }
        let OpKind::Map(k, _) = self.arg_kind(args.first()) else {
            return None;
        };
        if *k != OpKind::Str {
            return None;
        }
        let m = argv.first().map(String::as_str).unwrap_or("");
        Some(if nat.name == "keys" {
            format!("array_map('strval', array_keys({m}))")
        } else {
            format!("array_map(null, array_map('strval', array_keys({m})), array_values({m}))")
        })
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
                "function __phorj_unique($xs, $m = 0) {",
                "foreach ($xs as $x) { if (__phorj_search($x, $out, $m) === false) { $out[] = $x; } }",
            ),
            // a's elements NOT in b / ALSO in b, keeping a's order and duplicates (NOT `array_diff`,
            // which string-compares).
            (
                users[1],
                "function __phorj_list_difference($a, $b, $m = 0) {",
                "foreach ($a as $x) { if (__phorj_search($x, $b, $m) === false) { $out[] = $x; } }",
            ),
            (
                users[2],
                "function __phorj_list_intersection($a, $b, $m = 0) {",
                "foreach ($a as $x) { if (__phorj_search($x, $b, $m) !== false) { $out[] = $x; } }",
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
                "function __phorj_index_of($xs, $needle, $m = 0) {",
                "$xs",
            ),
            (
                users[4],
                "function __phorj_last_index_of($xs, $needle, $m = 0) {",
                "array_reverse($xs, true)",
            ),
        ];
        for (on, head, xs) in index {
            if on {
                self.line(head);
                self.indent += 1;
                self.line(&format!("$i = __phorj_search($needle, {xs}, $m);"));
                self.line("return $i === false ? null : $i;");
                self.indent -= 1;
                self.line("}");
            }
        }
    }

    /// `List.sort`/`sortDescending`/`min`/`max` over a `List<decimal>`, and `minBy`/`maxBy` whose
    /// lambda declares a `decimal` key: the helper's `$dec` flag makes it compare through
    /// `__phorj_dec_cmp` instead of `strcmp` on the decimal strings (LIST-DECIMAL-ORDER, DEC-604).
    fn decimal_order_php(
        &mut self,
        nat: &NativeFn,
        args: &[Expr],
        argv: &[String],
    ) -> Option<String> {
        if nat.module != "Core.List" {
            return None;
        }
        let dec = match nat.name {
            "sort" | "sortDescending" | "min" | "max" => {
                self.held_kind(args.first(), false) == OpKind::Decimal
            }
            // The key's declared type: a lambda's, or a named top-level function's (not a local).
            "minBy" | "maxBy" => match args.get(1) {
                Some(Expr::Lambda { ret: Some(rt), .. }) => kind_of_type(rt) == OpKind::Decimal,
                // `function(string w) => expr` declares no return: the body expression's kind.
                // The lambda's own parameters shadow every outer local while its body is read.
                Some(Expr::Lambda {
                    params,
                    ret: None,
                    body: LambdaBody::Expr(e),
                    ..
                }) => {
                    self.local_kinds.push(
                        params
                            .iter()
                            .map(|p| (p.name.clone(), kind_of_type(&p.ty)))
                            .collect(),
                    );
                    let k = self.expr_kind(e);
                    self.local_kinds.pop();
                    k == OpKind::Decimal
                }
                Some(Expr::Ident(name, _)) => {
                    !self.local_kinds.iter().any(|s| s.contains_key(name))
                        && self.fn_ret_kinds.get(name) == Some(&OpKind::Decimal)
                }
                _ => false,
            },
            _ => false,
        };
        if !dec {
            return None;
        }
        self.gates.uses_dec_cmp = true;
        let a = |i: usize| argv.get(i).map(String::as_str).unwrap_or("");
        Some(match nat.name {
            "sort" => format!("__phorj_sort({}, true)", a(0)),
            "sortDescending" => format!("array_reverse(__phorj_sort({}, true))", a(0)),
            "min" => format!("__phorj_min({}, true)", a(0)),
            "max" => format!("__phorj_max({}, true)", a(0)),
            "minBy" => format!("__phorj_min_by({}, {}, true)", a(0), a(1)),
            _ => format!("__phorj_max_by({}, {}, true)", a(0), a(1)),
        })
    }
}
