//! `__phorj_debug_render`: `Debug.dump`'s text in the generated PHP (DEC-238), the twin of
//! `ext/debug/natives.rs::render`, byte for byte.
//!
//! A PHP value does not say all of it: a `decimal` and `bytes` are strings, a map with string or bool
//! keys holds ints, an empty map is an empty list. `$s` says it, the shape of the value's static type
//! (`checker::DumpShape`): `checker::thread_dump_shapes` hands it to the renderer, and
//! `__phorj_debug_fields` has the shapes of the declared fields of each class and enum variant.

use super::*;
use crate::checker::{interface_names, DumpShape};

const HELPER: &str = r#"function __phorj_debug_quote($s) {
    return '"' . strtr($s, ["\\" => '\\\\', '"' => '\\"', "\n" => '\\n', "\r" => '\\r', "\t" => '\\t']) . '"';
}
function __phorj_debug_text($v, $of) {
    if ($of === 'd') { return $v; }
    if ($of !== 'b') { return __phorj_debug_quote($v); }
    $more = strlen($v) - 32;
    return 'b"' . bin2hex(substr($v, 0, 32)) . '"' . ($more > 0 ? " (+$more more)" : '');
}
function __phorj_debug_key($k, $of) {
    if ($of === 'b') { return $k ? 'true' : 'false'; }
    return $of === 's' || is_string($k) ? __phorj_debug_quote((string) $k) : (string) $k;
}
function __phorj_debug_wrap($open, $close, $parts, $indent) {
    if (count($parts) === 0) { return $open . $close; }
    $spacey = substr($open, -1) === '{';
    $inline = $open . ($spacey ? ' ' : '') . implode(', ', $parts) . ($spacey ? ' ' : '') . $close;
    if (strlen($inline) <= 60 && strpos($inline, "\n") === false) { return $inline; }
    $pad = str_repeat('    ', $indent + 1); $end = str_repeat('    ', $indent);
    $body = array_map(function ($p) use ($pad) { return $pad . $p; }, $parts);
    return $open . "\n" . implode("\n", $body) . "\n" . $end . $close;
}
function __phorj_debug_shape($s, ...$args) {
    return is_string($s) ? __phorj_debug_bind(json_decode($s, true), array_map(fn($a) => __phorj_debug_shape($a), $args)) : $s;
}
function __phorj_debug_bind($s, $args) {
    if (!is_array($s)) { return $s; }
    if (isset($s['p'])) { return $args[$s['p']] ?? 0; }
    if (is_array($s['m'] ?? 0)) { $s['m'] = $args[$s['m']['p']]['k'] ?? '?'; }
    foreach ($s as $x => $v) { $s[$x] = __phorj_debug_bind($v, $args); }
    return $s;
}
function __phorj_debug_render($v, $indent = 0, $seen = [], $s = 0) {
    if ($v === null) { return 'null'; }
    if ($v instanceof __PhorjEmpty) { return 'empty'; }
    if (is_bool($v)) { return $v ? 'true' : 'false'; }
    if (is_int($v) || is_float($v)) { return __phorj_str($v); }
    if (is_string($v)) { return __phorj_debug_text($v, $s['s'] ?? ''); }
    if (is_array($v)) {
        $parts = [];
        if (!isset($s['m']) && array_is_list($v)) {
            foreach ($v as $i => $e) { $parts[] = __phorj_debug_render($e, $indent + 1, $seen, $s['t'][$i] ?? $s['e'] ?? 0); }
            return __phorj_debug_wrap('[', ']', $parts, $indent);
        }
        foreach ($v as $k => $e) { $parts[] = __phorj_debug_key($k, $s['m'] ?? '') . ' => ' . __phorj_debug_render($e, $indent + 1, $seen, $s['e'] ?? 0); }
        return __phorj_debug_wrap('{', '}', $parts, $indent);
    }
    if ($v instanceof __PhorjSet) { return __phorj_debug_wrap('Set {', '}', array_map(fn($e) => __phorj_debug_render($e, 0, [], $s['e'] ?? 0), $v->toList()), $indent); }
    if ($v instanceof \Closure) { return '<function>'; }
    if (is_object($v)) {
        if (in_array($v, $seen, true)) { return '*RECURSION*'; }
        $seen[] = $v;
        $cls = get_class($v);
        if ($cls === 'Secret' || $cls === 'Main\\Secret') { return 'SECRET_REDACTED'; }
        $of = __phorj_debug_fields()[$cls] ?? [];
        $args = $s['g'] ?? [];
        if (count($of) > 0) { foreach (__phorj_debug_held()[$cls] ?? [] as $i => $p) { $args[$i] = __phorj_debug_shape(((array) $v)[chr(0) . $cls . chr(0) . '__phorj_dump_' . $p] ?? 0); } }
        $of = array_map(fn($f) => __phorj_debug_bind($f, $args), $of);
        $enums = __phorj_debug_enums();
        if (isset($enums[$cls])) {
            [$en, $var] = $enums[$cls];
            $parts = [];
            foreach (get_object_vars($v) as $k => $p) { $parts[] = __phorj_debug_render($p, $indent + 1, $seen, $of[$k] ?? 0); }
            return count($parts) === 0 ? ($en . '.' . $var) : ($en . '.' . $var . '(' . implode(', ', $parts) . ')');
        }
        if (str_starts_with($cls, 'Main\\') && strpos($cls, '\\', 5) === false) { $cls = substr($cls, 5); }
        $vars = [];
        foreach (__phorj_own_fields($v) as $k => $p) { $j = strrpos($k, chr(0)); $k = $j === false ? $k : substr($k, $j + 1); $vars[$k] = [$k, $p, $of[$k] ?? 0]; }
        ksort($vars);
        $parts = [];
        foreach ($vars as [$k, $p, $is]) { $parts[] = $k . ': ' . __phorj_debug_render($p, $indent + 1, $seen, $is); }
        if (count($parts) === 0) { return $cls . ' {}'; }
        return __phorj_debug_wrap($cls . ' {', '}', $parts, $indent);
    }
    return '<' . gettype($v) . '>';
}"#;

/// In a program where two classes of one instance each have a private field of one name, a field shows
/// whose it is: `Base.x`.
const TWO_PRIVATE: (&str, &str) = (
    "        ksort($vars);\n",
    "        $shown = [];
        foreach ($vars as $k => $row) { $by = explode('__phorj_of_', $k); $of = $by[0]; $by = strtr($by[1] ?? '', ['_1' => '_', '_2' => '\\\\']); $row[0] = $by === '' ? $k : $by . '.' . $of; $shown[$of . chr(0) . $by] = $row; }
        ksort($shown, SORT_STRING); $vars = $shown;\n",
);

/// The shape of each field that has one, for `field_rows`.
pub(super) fn dump_fields(program: &Program) -> eq_shape::FieldTable<DumpShape> {
    let interfaces = interface_names(program);
    let shape = |ty: &Type| DumpShape::of_type(ty, &interfaces);
    eq_shape::field_table(program, shape, |s| s.php() != "0")
}

/// Whether some field is a map with a type parameter's values as keys.
pub(super) fn keys_a_param(program: &Program) -> bool {
    let fields = dump_fields(program);
    let mut fields = fields.values().flatten();
    fields.any(|(_, s)| s.keys_a_param())
}

/// PHP that gives the program's own class `RoundingMode` its name back (`names::php_class_name`).
pub(super) fn own_name(var: &str) -> String {
    format!("if ({var} === 'RoundingMode_') {{ {var} = 'RoundingMode'; }}")
}

impl Transpiler {
    /// A call of the helper that puts shapes into a shape, as `checker/dump_witness.rs` writes it.
    pub(super) fn emit_dump_shape(&mut self, args: &[Expr]) -> Result<String, String> {
        let bs = if self.namespaced { "\\" } else { "" };
        let name = crate::checker::DUMP_HELPER;
        Ok(format!("{bs}{name}({})", self.emit_args(args)?))
    }

    /// What the printer has to know of the type parameters of the program's classes.
    pub(super) fn seed_dumps(&mut self, program: &Program, reified: &crate::checker::Reified) {
        if !reified.dumps.on {
            return;
        }
        let names = |ids: &[crate::checker::CarryId]| ids.iter().map(|(_, p)| p.clone()).collect();
        let classes = reified.keys.classes.iter();
        self.class_params = classes.map(|(c, ids)| (c.clone(), names(ids))).collect();
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            let held: Vec<String> = c
                .members
                .iter()
                .filter_map(|m| match m {
                    ClassMember::Field { name, .. } => {
                        name.strip_prefix(crate::checker::DUMP_PREFIX)
                    }
                    _ => None,
                })
                .map(str::to_string)
                .collect();
            if !held.is_empty() {
                self.dump_held.insert(c.name.clone(), held);
            }
        }
    }

    /// The body of `__phorj_debug_held`: the type parameters each instance keeps the shape of, by index.
    fn held_rows(&self) -> String {
        let rows = self.dump_held.iter().map(|(class, held)| {
            let params = self.class_params.get(class).into_iter().flatten();
            let cols: Vec<String> = params
                .enumerate()
                .filter(|(_, p)| held.contains(p))
                .map(|(at, p)| format!("{at} => '{p}'"))
                .collect();
            let class = self.runtime_class(class, names::php_class_decl(class));
            format!("'{class}' => [{}]", cols.join(", "))
        });
        rows.collect::<Vec<_>>().join(", ")
    }

    /// Whether the entry package has a class of its own called `RoundingMode`.
    pub(super) fn own_rounding_mode(&self) -> bool {
        self.classes.contains("RoundingMode")
    }

    /// Emit `__phorj_debug_render` and what it calls (under `uses_debug_render`).
    pub(super) fn emit_debug_helper(&mut self) {
        let two = {
            let mut names = self.class_field_kinds.values().flat_map(HashMap::keys);
            names.any(|n| crate::ast::private_source(n).is_some())
        };
        let mut helper = HELPER.replace("SECRET_REDACTED", crate::value::SECRET_REDACTED);
        if two {
            helper = helper.replacen(TWO_PRIVATE.0, TWO_PRIVATE.1, 1);
        }
        if self.own_rounding_mode() {
            let last = "        $vars = [];\n";
            helper = helper.replacen(last, &format!("        {}\n{last}", own_name("$cls")), 1);
        }
        for l in helper.lines() {
            if self.gates.uses_set || !l.contains("instanceof __PhorjSet") {
                self.line(l);
            }
        }
        // Functions, not constants: PHP hoists a function above the `main();` call that comes first.
        let esc = super::escapes::php_escape;
        let rows = self.debug_enum_rows.iter();
        let rows: Vec<String> = rows
            .map(|(cls, en, var)| format!("'{}' => ['{}', '{}']", esc(cls), esc(en), esc(var)))
            .collect();
        self.line(&format!(
            "function __phorj_debug_enums() {{ return [{}]; }}",
            rows.join(", ")
        ));
        let fields = self.field_rows(&self.dump_fields, |s, owner, class| {
            // A parent's type parameter is the one of its name here (`checker/heir_bounds.rs`).
            let none = Vec::new();
            let params = |c: &str| self.class_params.get(c).unwrap_or(&none);
            let to = |at: usize| match owner == class {
                true => Some(at),
                false => {
                    let name = params(owner).get(at)?;
                    params(class).iter().position(|p| p == name)
                }
            };
            s.renumbered(&to).php()
        });
        let held = self.held_rows();
        self.line(&format!(
            "function __phorj_debug_held() {{ static $h = [{held}]; return $h; }}"
        ));
        self.line(&format!(
            "function __phorj_debug_fields() {{ static $f = [{fields}]; return $f; }}"
        ));
    }
}
