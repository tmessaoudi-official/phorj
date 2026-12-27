//! PHP transpiler — injected-`Json` helper hierarchy + the `Core.Reflection` table.

use super::*;

impl Transpiler {
    /// The `Core.Json` recursive helpers (each gated by its `uses_json_*` flag). They walk the injected
    /// `Json` enum's PHP class hierarchy — the enum-scoped variant classes `Json_Null`/`Json_Bool`/
    /// `Json_Int`/… (DEC-329.3). Encoding
    /// mirrors the Rust `ext::json` kernels byte-for-byte: a string scalar uses native
    /// `json_encode` (authoritative escaping); a float uses `__phorj_float` (positional shortest
    /// round-trip — NOT json's scientific notation, so it matches interp/VM); structure is
    /// hand-walked. Decoding delegates to native `json_decode` (objects → `stdClass` so `{}` ≠ `[]`),
    /// returning `null` on any parse error (`json_fault_php` then says where and why), then rebuilds the
    /// enum hierarchy.
    pub(super) fn emit_json_helpers(&mut self) {
        // The injected `Json` enum is a `package Main` type, so its PHP variant classes live in
        // `\Main\` in a multi-package (namespaced) program but in the global namespace in a flat one.
        // These runtime helpers are emitted in the nameless global block, so a bare `instanceof Obj`
        // would resolve to `\Obj` (global) and never match the real `\Main\Obj` — every `instanceof`
        // would fall through to the object branch (the multi-package core.json bug). Qualify the
        // variant class references with `\Main\` when namespaced; empty (bare) when flat.
        // ⚠ DEC-455.11: do NOT copy this per-family `jp` pattern to a new prelude. It was applied
        // here and never carried to Http/Regex/Decimal/Session, which is exactly how those four
        // came to emit PHP that fatalled from a project. `emit_program_namespaced` now aliases every
        // Main-bucket class into the global block, so a new prelude's helpers need nothing at all.
        // This prefix is kept only because it is already correct and removing it is pure churn.
        let jp = if self.namespaced { "\\Main\\" } else { "" };
        if self.gates.uses_json_encode {
            // `$f`: `json_encode` flags for strings and keys (DEC-657's `stringifyWith`); 0 = its default.
            self.line("function __phorj_json_encode($j, $f = 0) {");
            self.indent += 1;
            self.line(&format!(
                "if ($j instanceof {jp}Json_Null) {{ return \"null\"; }}"
            ));
            self.line(&format!(
                "if ($j instanceof {jp}Json_Bool) {{ return $j->value ? \"true\" : \"false\"; }}"
            ));
            self.line(&format!(
                "if ($j instanceof {jp}Json_Int) {{ return (string)$j->value; }}"
            ));
            self.line(&format!(
                "if ($j instanceof {jp}Json_Float) {{ return __phorj_float($j->value); }}"
            ));
            self.line(&format!(
                "if ($j instanceof {jp}Json_String) {{ return json_encode($j->value, $f); }}"
            ));
            self.line(&format!("if ($j instanceof {jp}Json_Array) {{"));
            self.indent += 1;
            self.line("$parts = [];");
            self.line("foreach ($j->items as $x) { $parts[] = __phorj_json_encode($x, $f); }");
            self.line("return \"[\" . implode(\",\", $parts) . \"]\";");
            self.indent -= 1;
            self.line("}");
            self.line("$parts = [];");
            self.line(
                "foreach ($j->entries as $k => $v) { $parts[] = json_encode((string)$k, $f) . \":\" . __phorj_json_encode($v, $f); }",
            );
            self.line("return \"{\" . implode(\",\", $parts) . \"}\";");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_json_encode_with {
            // DEC-657: a cleared `JsonOptions` flag is PHP's `JSON_UNESCAPED_*` flag.
            self.line(
                "function __phorj_json_encode_with($j, $o) { return __phorj_json_encode($j, ($o->escapeUnicode ? 0 : JSON_UNESCAPED_UNICODE) | ($o->escapeSlashes ? 0 : JSON_UNESCAPED_SLASHES)); }",
            );
        }
        if self.gates.uses_json_pretty {
            self.line(
                "function __phorj_json_encode_pretty($j) { return __phorj_json_pretty($j, 0); }",
            );
            self.line("function __phorj_json_pretty($j, $indent) {");
            self.indent += 1;
            self.line(&format!(
                "if ($j instanceof {jp}Json_Array && count($j->items) > 0) {{"
            ));
            self.indent += 1;
            self.line("$pad = str_repeat(\" \", $indent + 4);");
            self.line("$parts = [];");
            self.line(
                "foreach ($j->items as $x) { $parts[] = $pad . __phorj_json_pretty($x, $indent + 4); }",
            );
            self.line(
                "return \"[\\n\" . implode(\",\\n\", $parts) . \"\\n\" . str_repeat(\" \", $indent) . \"]\";",
            );
            self.indent -= 1;
            self.line("}");
            self.line(&format!(
                "if ($j instanceof {jp}Json_Object && count($j->entries) > 0) {{"
            ));
            self.indent += 1;
            self.line("$pad = str_repeat(\" \", $indent + 4);");
            self.line("$parts = [];");
            self.line(
                "foreach ($j->entries as $k => $v) { $parts[] = $pad . json_encode((string)$k) . \": \" . __phorj_json_pretty($v, $indent + 4); }",
            );
            self.line(
                "return \"{\\n\" . implode(\",\\n\", $parts) . \"\\n\" . str_repeat(\" \", $indent) . \"}\";",
            );
            self.indent -= 1;
            self.line("}");
            self.line("return __phorj_json_encode($j);");
            self.indent -= 1;
            self.line("}");
        }
        self.emit_json_fault_helpers();
        if self.gates.uses_json_decode {
            self.line("function __phorj_json_decode($s) {");
            self.indent += 1;
            self.line("$d = json_decode($s);");
            // An object key starting with NUL is not a valid PHP property name, so `json_decode` into
            // objects refuses the whole document. Then every key is prefixed with one letter, the text is
            // decoded again, and the build strips the letter back off. The scan walks the text string token
            // by string token (a byte scan, never a regex: a match could start at a closing quote, and PCRE
            // limits would make a large document fail), so a string is a key exactly when `:` follows it.
            // Adding a letter inside a string never makes an invalid document valid.
            self.line("$strip = 0;");
            self.line("if (json_last_error() === JSON_ERROR_INVALID_PROPERTY_NAME) {");
            self.indent += 1;
            self.line("$d = json_decode(__phorj_json_prefix_keys($s));");
            self.line("$strip = 1;");
            self.indent -= 1;
            self.line("}");
            self.line("if (json_last_error() !== JSON_ERROR_NONE) { return null; }");
            self.line("return __phorj_json_build($d, $strip);");
            self.indent -= 1;
            self.line("}");
            self.line("function __phorj_json_prefix_keys($s) {");
            self.indent += 1;
            self.line("$t = ''; $n = strlen($s); $i = 0;");
            self.line(r#"while (($q = strpos($s, '"', $i)) !== false) {"#);
            self.indent += 1;
            self.line("$t .= substr($s, $i, $q - $i); $j = $q + 1;");
            self.line(r#"while ($j < $n) { $j += strcspn($s, "\"\\", $j); if ($j < $n && $s[$j] === '\\') { $j += 2; continue; } break; }"#);
            self.line("if ($j >= $n) { $t .= substr($s, $q); $i = $n; break; }");
            self.line(r#"$k = $j + 1 + strspn($s, " \t\n\r", $j + 1);"#);
            self.line(r#"$t .= ($k < $n && $s[$k] === ':') ? '"k' . substr($s, $q + 1, $j - $q) : substr($s, $q, $j - $q + 1);"#);
            self.line("$i = $j + 1;");
            self.indent -= 1;
            self.line("}");
            self.line("return $t . substr($s, $i);");
            self.indent -= 1;
            self.line("}");
            self.line("function __phorj_json_build($d, $strip = 0) {");
            self.indent += 1;
            self.line(&format!(
                "if (is_null($d)) {{ return new {jp}Json_Null(); }}"
            ));
            self.line(&format!(
                "if (is_bool($d)) {{ return new {jp}Json_Bool($d); }}"
            ));
            self.line(&format!(
                "if (is_int($d)) {{ return new {jp}Json_Int($d); }}"
            ));
            self.line(&format!(
                "if (is_float($d)) {{ return new {jp}Json_Float($d); }}"
            ));
            self.line(&format!(
                "if (is_string($d)) {{ return new {jp}Json_String($d); }}"
            ));
            self.line("if (is_array($d)) {");
            self.indent += 1;
            self.line("$items = [];");
            self.line("foreach ($d as $x) { $items[] = __phorj_json_build($x, $strip); }");
            self.line(&format!("return new {jp}Json_Array($items);"));
            self.indent -= 1;
            self.line("}");
            self.line("$entries = [];");
            self.line(
                "foreach (get_object_vars($d) as $k => $v) { $entries[substr((string)$k, $strip)] = __phorj_json_build($v, $strip); }",
            );
            self.line(&format!("return new {jp}Json_Object($entries);"));
            self.indent -= 1;
            self.line("}");
        }
        // NDJSON (JSON Lines). `parse_lines` reuses `__phorj_json_decode` (gated via uses_json_decode);
        // `stringify_lines` reuses `__phorj_json_encode` (uses_json_encode). Split/join + the pre-8.6 `trim()`
        // default set (passed EXPLICITLY: 8.6 added `\f` to the default) match the Rust `json_parse_lines`/`json_stringify_lines` exactly.
        if self.gates.uses_json_parse_lines {
            self.line("function __phorj_json_parse_lines($s) {");
            self.indent += 1;
            self.line("$out = [];");
            self.line("$start = 0;");
            self.line("foreach (explode(\"\\n\", $s) as $line) {");
            self.indent += 1;
            self.line("$t = ltrim($line, \" \\t\\n\\r\\0\\x0B\");");
            self.line("$at = $start + strlen($line) - strlen($t);");
            self.line("$start += strlen($line) + 1;");
            self.line("$t = rtrim($t, \" \\t\\n\\r\\0\\x0B\");");
            self.line("if ($t === \"\") { continue; }");
            self.line("$j = __phorj_json_decode($t);");
            self.line("if ($j === null) { [$i, $why] = __phorj_json_fault($t); return __phorj_json_failure($at + $i, $why); }");
            self.line("$out[] = $j;");
            self.indent -= 1;
            self.line("}");
            self.line("return new Result_Success($out);");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_json_stringify_lines {
            self.line("function __phorj_json_stringify_lines($xs) {");
            self.indent += 1;
            self.line("$parts = [];");
            self.line("foreach ($xs as $x) { $parts[] = __phorj_json_encode($x); }");
            self.line("return implode(\"\\n\", $parts);");
            self.indent -= 1;
            self.line("}");
        }
        // Core.Ini — a hand-rolled simple INI parser matching `ext::ini::natives::ini_parse` line-for-line
        // (NOT PHP `parse_ini_string`, whose type-coercion Phorj deliberately rejects). The pre-8.6 `trim()`
        // default set (passed explicitly, see above) matches the Rust `trim_matches`; overwriting an existing key keeps its position
        // (PHP array semantics == `build_map`). Returns a PHP array = the `Map<string,string>` value.
        if self.gates.uses_ini_parse {
            self.line("function __phorj_ini_parse($s) {");
            self.indent += 1;
            self.line("$out = [];");
            self.line("$section = \"\";");
            self.line("foreach (explode(\"\\n\", $s) as $line) {");
            self.indent += 1;
            self.line("$t = trim($line, \" \\t\\n\\r\\0\\x0B\");");
            self.line("if ($t === \"\" || $t[0] === \";\" || $t[0] === \"#\") { continue; }");
            self.line("if ($t[0] === \"[\" && substr($t, -1) === \"]\") { $section = trim(substr($t, 1, -1), \" \\t\\n\\r\\0\\x0B\"); continue; }");
            self.line("$eq = strpos($t, \"=\");");
            self.line("if ($eq === false) { continue; }");
            self.line("$key = trim(substr($t, 0, $eq), \" \\t\\n\\r\\0\\x0B\");");
            self.line("$val = trim(substr($t, $eq + 1), \" \\t\\n\\r\\0\\x0B\");");
            self.line("$full = $section === \"\" ? $key : $section . \".\" . $key;");
            self.line("$out[$full] = $val;");
            self.indent -= 1;
            self.line("}");
            self.line("return $out;");
            self.indent -= 1;
            self.line("}");
        }
        // `Core.Option` combinators (Wave B B-2a) — over the injected `Option_Some`/`Option_None` PHP classes (no
        // builtin analog). The receiver is a param, so it is bound once (no double-eval of the call-site
        // argument expression). `map`/`filter` re-wrap; `andThen`'s `$f` itself returns an Option.
        if self.gates.uses_option_map {
            self.line("function __phorj_option_map($o, $f) {");
            self.indent += 1;
            self.line("return $o instanceof Option_Some ? new Option_Some($f($o->value)) : $o;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_option_and_then {
            self.line("function __phorj_option_and_then($o, $f) {");
            self.indent += 1;
            self.line("return $o instanceof Option_Some ? $f($o->value) : $o;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_option_filter {
            self.line("function __phorj_option_filter($o, $f) {");
            self.indent += 1;
            self.line(
                "return ($o instanceof Option_Some && $f($o->value)) ? $o : new Option_None();",
            );
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_option_get_or_else {
            self.line("function __phorj_option_get_or_else($o, $d) {");
            self.indent += 1;
            self.line("return $o instanceof Option_Some ? $o->value : $d;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_option_of_nullable {
            self.line("function __phorj_option_of_nullable($v) {");
            self.indent += 1;
            self.line("return $v === null ? new Option_None() : new Option_Some($v);");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_option_to_nullable {
            self.line("function __phorj_option_to_nullable($o) {");
            self.indent += 1;
            self.line("return $o instanceof Option_Some ? $o->value : null;");
            self.indent -= 1;
            self.line("}");
        }
        // `Core.Result` combinators (Wave B B-2b, DEC-185) over the injected `Result_Success`/
        // `Result_Failure` PHP classes (`->value`, `->error`). The receiver is a param (bound once, no
        // double-eval). `map`/`mapErr` re-wrap the touched arm and pass the other through unchanged;
        // `andThen`/`orElse` bind (the `$f` itself returns a Result). `toOption` bridges to the Option
        // injection's classes. `isSuccess`/`isFailure` are emitted inline at the call site.
        if self.gates.uses_result_map {
            self.line("function __phorj_result_map($r, $f) {");
            self.indent += 1;
            self.line(
                "return $r instanceof Result_Success ? new Result_Success($f($r->value)) : $r;",
            );
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_result_map_err {
            self.line("function __phorj_result_map_err($r, $f) {");
            self.indent += 1;
            self.line(
                "return $r instanceof Result_Failure ? new Result_Failure($f($r->error)) : $r;",
            );
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_result_and_then {
            self.line("function __phorj_result_and_then($r, $f) {");
            self.indent += 1;
            self.line("return $r instanceof Result_Success ? $f($r->value) : $r;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_result_get_or_else {
            self.line("function __phorj_result_get_or_else($r, $d) {");
            self.indent += 1;
            self.line("return $r instanceof Result_Success ? $r->value : $d;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_result_or_else {
            self.line("function __phorj_result_or_else($r, $f) {");
            self.indent += 1;
            self.line("return $r instanceof Result_Success ? $r : $f($r->error);");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_result_to_option {
            self.line("function __phorj_result_to_option($r) {");
            self.indent += 1;
            self.line("return $r instanceof Result_Success ? new Option_Some($r->value) : new Option_None();");
            self.indent -= 1;
            self.line("}");
        }
    }

    /// Emit `__phorj_reflect_of($v, $kind)` + its static table, built from the SAME `ClassTables` the
    /// Rust backends read — so `Reflect.interfaces`/`parents`/… are byte-identical by construction
    /// (no reliance on PHP's `class_implements`/`get_class_methods` with their own semantics). A
    /// non-object → `[]`; an unknown class / kind → `[]` (matching the Rust `unwrap_or_default`).
    pub(super) fn emit_reflect_table(&mut self) {
        // The union of every class that appears in any table, in sorted (BTreeMap) order.
        let mut classes: std::collections::BTreeSet<&String> = std::collections::BTreeSet::new();
        for m in [
            &self.class_tables.interfaces,
            &self.class_tables.parents,
            &self.class_tables.methods,
            &self.class_tables.fields,
        ] {
            classes.extend(m.keys());
        }
        let php_list = |names: &[String]| -> String {
            // A witness of the emitted class (`checker::key_witness`) is no field of the program's.
            let said = names.iter().filter(|n| !n.starts_with("__phorj_"));
            let items: Vec<String> = said.map(|n| format!("'{}'", php_escape(n))).collect();
            format!("[{}]", items.join(", "))
        };
        // Build every entry string up front (immutable borrow of `class_tables`), then emit (which
        // borrows `self` mutably via `line`) — avoids a borrow conflict.
        let empty = Vec::new();
        let entries: Vec<String> = classes
            .iter()
            .map(|c| {
                format!(
                    "'{}' => ['interfaces' => {}, 'parents' => {}, 'methods' => {}, 'fields' => {}],",
                    php_escape(c),
                    php_list(self.class_tables.interfaces.get(*c).unwrap_or(&empty)),
                    php_list(self.class_tables.parents.get(*c).unwrap_or(&empty)),
                    php_list(self.class_tables.methods.get(*c).unwrap_or(&empty)),
                    php_list(self.class_tables.fields.get(*c).unwrap_or(&empty)),
                )
            })
            .collect();
        self.line("function __phorj_reflect_of($v, $kind) {");
        self.indent += 1;
        self.line("if (!is_object($v)) { return []; }");
        self.line("static $t = [");
        self.indent += 1;
        for e in entries {
            self.line(&e);
        }
        self.indent -= 1;
        self.line("];");
        // A `Main` class is keyed bare; namespaced emission puts it in `namespace Main`.
        self.line("$c = get_class($v);");
        self.line("if (str_starts_with($c, 'Main\\\\') && strpos($c, '\\\\', 5) === false) { $c = substr($c, 5); }");
        if self.own_rounding_mode() {
            self.line(&super::runtime_php_debug::own_name("$c"));
        }
        self.line("return $t[$c][$kind] ?? [];");
        self.indent -= 1;
        self.line("}");
    }

    /// `Reflect.className($v)` — object's runtime class name, else null (closures null on both sides).
    /// DEC-329.3 fallout: an enum variant is a scoped PHP class (`Color_Green`), so raw `get_class`
    /// diverges from the interpreter's bare variant (`Green`). The `$variants` map (scoped LEAF → bare,
    /// built from `variant_fields`; keys unique per the `E-TRANSPILE-VARIANT-COLLISION` guard) restores
    /// parity; a regular class is absent from the map and falls through unchanged. Tier-1 (`php -n`).
    pub(super) fn emit_class_name_helper(&mut self) {
        if !self.gates.uses_reflect_class_name {
            return;
        }
        let mut rows: Vec<String> = self
            .variant_fields
            .keys()
            .map(|(en, v)| {
                format!(
                    "'{}' => '{}',",
                    super::php_scoped_variant_name(en, v),
                    super::last_segment(v)
                )
            })
            .collect();
        rows.sort();
        self.line("function __phorj_class_name($v) {");
        self.indent += 1;
        self.set_line("if ($v instanceof __PhorjSet) { return null; }");
        self.line("if (!is_object($v) || $v instanceof \\Closure || $v instanceof __PhorjEmpty) { return null; }");
        self.line("$c = get_class($v);");
        self.line("static $variants = [");
        self.indent += 1;
        for r in rows {
            self.line(&r);
        }
        self.indent -= 1;
        self.line("];");
        self.line("$p = strrpos($c, '\\\\');");
        self.line("if (isset($variants[$p !== false ? substr($c, $p + 1) : $c])) { return $variants[$p !== false ? substr($c, $p + 1) : $c]; }");
        // A `Main` class is named bare on the Rust legs; namespaced emission puts it in `namespace Main`.
        self.line("if (str_starts_with($c, 'Main\\\\') && strpos($c, '\\\\', 5) === false) { $c = substr($c, 5); }");
        if self.own_rounding_mode() {
            self.line(&super::runtime_php_debug::own_name("$c"));
        }
        self.line("return $c;");
        self.indent -= 1;
        self.line("}");
    }
}
