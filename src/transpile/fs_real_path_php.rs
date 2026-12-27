//! PHP transpiler — `__phorj_fs_real_path` (G11c, DEC-744), emitted with the other `__phorj_fs_*`
//! helpers (`uses_fs`).
//!
//! PHP's `realpath` answers `false` with no reason; `__phorj_fs_gone` has the system's (a missing
//! component, a file with more after it, a folder that cannot be searched, a loop of links, a working
//! directory that was removed). `clearstatcache(true)` first: PHP caches `realpath` answers, so a link moved
//! since the last call would resolve to its old target. `''` is refused before `realpath`, which would answer
//! the working directory, and an answer that is not UTF-8 is a `FileSystemIoError`, as on the native legs (a
//! `string` cannot hold it).

pub(super) const FS_REAL_PATH_HELPER: &str = r#"function __phorj_fs_real_path($p) {
if ($e = __phorj_fs_nul('realPath', $p)) { return $e; }
clearstatcache(true);
$r = $p === '' ? false : realpath($p);
if ($r === false) { return __phorj_fs_err(__phorj_fs_gone($p), 'realPath', $p); }
return preg_match('//u', $r) ? [true, $r]
    : __phorj_fs_err('FileSystemIoError', 'realPath', $p, 'it resolves to a path that is not UTF-8');
}"#;
