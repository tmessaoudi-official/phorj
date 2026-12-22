//! A map's keys as the program reads them (GENERIC-STRING-KEY-INT-PHP).
//!
//! PHP turns an integer-like string array key (`"1"`, `"-5"`) and every bool key into an int, and
//! `array_keys` gives the ints, so a key that comes back out of a map is turned back. What it was is the
//! operand's static kind here, or the argument `checker::key_witness` adds: `"s"`, `"b"`, or in a generic
//! body the parameter or field that holds one of those, or `false`.

use super::*;
use crate::ast::StrPart;
use crate::native::NativeFn;

const KEY: &str = "function __phorj_key($k, $w) { return $w === 's' ? (string) $k : ($w === 'b' ? (bool) $k : $k); }";

const KEYS: &str = r#"function __phorj_keys($m, $w) {
    $ks = [];
    foreach ($m as $k => $_) { $ks[] = __phorj_key($k, $w); }
    return $ks;
}"#;

impl Transpiler {
    /// `Map.keys` and `Map.entries` where the keys need turning back; `None` for the native's own text.
    pub(super) fn typed_keys_php(
        &mut self,
        nat: &NativeFn,
        args: &[Expr],
        argv: &[String],
    ) -> Option<String> {
        if nat.module != "Core.Map" || !matches!(nat.name, "keys" | "entries") {
            return None;
        }
        let kind = match args.get(1) {
            Some(Expr::Str(parts, _)) => match parts.as_slice() {
                [StrPart::Literal(w)] if w == "s" => OpKind::Str,
                _ => OpKind::Bool,
            },
            Some(_) => OpKind::Other,
            None => match args.first().map(|e| self.expr_kind(e)) {
                Some(OpKind::Map(k, _)) => *k,
                _ => return None,
            },
        };
        let m = argv.first().map(String::as_str).unwrap_or("");
        let keys = match (kind, argv.get(1)) {
            (OpKind::Str, _) => format!("array_map('strval', array_keys({m}))"),
            (OpKind::Bool, _) => format!("array_map('boolval', array_keys({m}))"),
            (_, Some(w)) => {
                self.gates.uses_map_keys = true;
                format!("__phorj_keys({m}, {w})")
            }
            (_, None) => return None,
        };
        Some(if nat.name == "keys" {
            keys
        } else {
            format!("array_map(null, {keys}, array_values({m}))")
        })
    }

    /// The call `checker::key_witness` puts at the start of a two-binding `for`.
    pub(super) fn emit_key_call(&mut self, args: &[Expr]) -> Result<String, String> {
        self.gates.uses_map_key = true;
        let bs = if self.namespaced { "\\" } else { "" };
        Ok(format!("{bs}__phorj_key({})", self.emit_args(args)?))
    }

    pub(super) fn emit_key_helpers(&mut self) {
        if self.gates.uses_map_key || self.gates.uses_map_keys {
            self.line(KEY);
        }
        if self.gates.uses_map_keys {
            for l in KEYS.lines() {
                self.line(l);
            }
        }
    }
}
