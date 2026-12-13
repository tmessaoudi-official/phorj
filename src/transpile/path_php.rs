//! PHP transpiler — `__phorj_path_normalize` (DEC-743), gated by `uses_path_normalize`.
//!
//! `Path.normalize` folds a path by its text with POSIX `normpath` rules; PHP has no such builtin
//! (`realpath` reads the disk and follows links). The helper walks the components as the native
//! `path_normalize_str` (`src/ext/path/natives.rs`) does, so the three legs return the same bytes.

use super::*;

impl Transpiler {
    pub(super) fn emit_path_normalize_helper(&mut self) {
        if !self.gates.uses_path_normalize {
            return;
        }
        for line in PATH_NORMALIZE_HELPER.lines() {
            self.line(line);
        }
    }
}

const PATH_NORMALIZE_HELPER: &str = r#"function __phorj_path_normalize($p) {
if ($p === '') { return '.'; }
$lead = (str_starts_with($p, '//') && !str_starts_with($p, '///')) ? 2 : (str_starts_with($p, '/') ? 1 : 0);
$out = [];
foreach (explode('/', $p) as $c) {
if ($c === '' || $c === '.') { continue; }
if ($c !== '..' || ($lead === 0 && count($out) === 0) || (count($out) > 0 && $out[count($out) - 1] === '..')) { $out[] = $c; }
else { array_pop($out); }
}
$s = str_repeat('/', $lead) . implode('/', $out);
return $s === '' ? '.' : $s;
}"#;
