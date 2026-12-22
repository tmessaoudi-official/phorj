//! PHP transpiler — the `__phorj_uri*` helpers of `Core.UriModule`, gated by `uses_uri`.

use super::*;

impl Transpiler {
    pub(super) fn emit_uri_helpers(&mut self) {
        if !self.gates.uses_uri {
            return;
        }
        // `Core.UriModule` (DEC-240) — thin wrappers over PHP 8.5's always-on `Uri\Rfc3986\Uri`
        // (the transpile twin; the Rust kernel is pinned to it byte-for-byte). Fallible
        // operations catch `Uri\InvalidUriException` into the same `<<E>>`-sentinel messages
        // the Rust natives produce; the injected `Uri` prelude classifies them into the typed
        // `UriError` taxonomy. `__phorj_uri` rebuilds the twin object from a stored raw form,
        // which is valid by construction (only parse/withers mint one) — it never throws.
        self.line("function __phorj_uri($raw) {");
        self.indent += 1;
        self.line("return new \\Uri\\Rfc3986\\Uri($raw);");
        self.indent -= 1;
        self.line("}");
        // The text form of `$u`. PHP writes a path that starts with `//` as is where no host stands in
        // front of it (it reads back as one), and a first segment with a `:` where no scheme does: a
        // dot segment in front keeps the path a path, as `kernel_norm::path_text` does.
        self.line("function __phorj_uri_text($u, $raw) {");
        self.indent += 1;
        self.line("$t = $raw ? $u->toRawString() : $u->toString();");
        self.line("if ($u->getRawHost() !== null) { return $t; }");
        self.line("$s = $u->getRawScheme(); $n = $s === null ? 0 : strlen($s) + 1;");
        self.line(
            "if (substr($t, $n, 2) === '//') { return substr($t, 0, $n) . '/.' . substr($t, $n); }",
        );
        self.line("return $s === null && str_contains(substr($t, 0, strcspn($t, '/?#')), ':') ? './' . $t : $t;");
        self.indent -= 1;
        self.line("}");
        self.line("function __phorj_uri_parse($s) {");
        self.indent += 1;
        self.line("try { new \\Uri\\Rfc3986\\Uri($s); return $s; }");
        self.line("catch (\\Uri\\InvalidUriException $e) { return '<<E>>' . $e->getMessage(); }");
        self.indent -= 1;
        self.line("}");
        self.line("function __phorj_uri_with($raw, $method, $v) {");
        self.indent += 1;
        self.line("try { return __phorj_uri_text(__phorj_uri($raw)->$method($v), true); }");
        self.line("catch (\\Uri\\InvalidUriException $e) { return '<<E>>' . $e->getMessage(); }");
        self.indent -= 1;
        self.line("}");
        self.line("function __phorj_uri_resolve($raw, $r) {");
        self.indent += 1;
        self.line("try { return __phorj_uri_text(__phorj_uri($raw)->resolve($r), true); }");
        self.line("catch (\\Uri\\InvalidUriException $e) { return '<<E>>' . $e->getMessage(); }");
        self.indent -= 1;
        self.line("}");
    }
}
