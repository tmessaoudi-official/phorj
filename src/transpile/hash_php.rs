//! PHP transpiler — the key-derivation helpers `__phorj_hash_hkdf` and `__phorj_hash_pbkdf2`.
//!
//! PHP reads a length of 0 as "the digest's full length" and reports the other bad lengths in its own
//! words; both legs refuse every length outside the function's range with one message (DEC-781). The
//! ranges are the native leg's constants, written into the PHP text, never a second copy.

use super::*;
use crate::ext::hash::{HKDF_MAX, HKDF_NO_KEY, PBKDF2_MAX};

impl Transpiler {
    pub(super) fn emit_key_derivation_helpers(&mut self) {
        let check = |max: i64, who: &str| {
            format!("if ($n < 1 || $n > {max}) {{ throw new \\Error('Hash.{who}: length must be 1..={max}'); }}")
        };
        if self.gates.uses_hash_hkdf {
            self.line("function __phorj_hash_hkdf($ikm, $salt, $info, $n) {");
            self.indent += 1;
            self.line(&check(HKDF_MAX, "hkdf"));
            self.line(&format!(
                "if ($ikm === '') {{ throw new \\Error('{HKDF_NO_KEY}'); }}"
            ));
            self.line("return hash_hkdf('sha256', $ikm, $n, $info, $salt);");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_hash_pbkdf2 {
            self.line("function __phorj_hash_pbkdf2($password, $salt, $iterations, $n) {");
            self.indent += 1;
            self.line(&check(PBKDF2_MAX, "pbkdf2"));
            self.line("return hash_pbkdf2('sha256', $password, $salt, $iterations, $n, true);");
            self.indent -= 1;
            self.line("}");
        }
    }
}
