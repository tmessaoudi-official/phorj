//! PHP transpiler — `__phorj_fs_real_path` (G11c, DEC-744), emitted with the other `__phorj_fs_*`
//! helpers (`uses_fs`).
//!
//! PHP's `realpath` answers `false` with no reason, so on a failure the helper walks the path itself,
//! as the OS does, to give the native leg's kind: each component is looked at with links followed
//! one hop at a time (a relative target from the link's own folder, `..` from the resolved folder, so
//! `link/..` is the target's parent), at most 40 hops (Linux's `MAXSYMLINKS`; past it, a loop, the
//! plain `FileSystemIoError`), a missing component `NotFound` (`PermissionDenied` when its folder
//! cannot be searched), a file with more after it `NotADirectory`. `clearstatcache(true)` first:
//! PHP caches `realpath` answers, so a link moved since the last call would resolve to its old target.
//! `''` is refused before `realpath`, which would answer the working directory, and an answer that is
//! not UTF-8 is a `FileSystemIoError`, as on the native legs (a `string` cannot hold it). A relative
//! path whose working directory was removed is `NotFound` (the OS's `ENOENT`), never walked from `/`: an NTS
//! PHP's `getcwd()` answers `false` there, a ZTS PHP's (the official `php:8.6-cli` image) answers `"/"`, which
//! `/proc/self/cwd` (`… (deleted)`) contradicts.

pub(super) const FS_REAL_PATH_HELPER: &str = r#"function __phorj_fs_real_path($p) {
if ($e = __phorj_fs_nul('FileSystemIoError', 'realPath', $p)) { return $e; }
if ($p === '') { return __phorj_fs_err('NotFound', 'realPath', $p); }
clearstatcache(true);
$r = realpath($p);
if ($r !== false) { return preg_match('//u', $r) ? [true, $r] : __phorj_fs_err('FileSystemIoError', 'realPath', $p); }
$todo = explode('/', $p);
$cur = str_starts_with($p, '/') ? '' : getcwd();
if ($cur === false || ($cur === '/' && ($l = @readlink('/proc/self/cwd')) !== false && $l !== '/')) { return __phorj_fs_err('NotFound', 'realPath', $p); }
$hops = 0;
while (count($todo) > 0) {
$c = array_shift($todo);
if ($c === '' || $c === '.') { continue; }
if ($c === '..') { $cur = $cur === '' ? '' : dirname($cur); if ($cur === '/') { $cur = ''; } continue; }
$next = $cur . '/' . $c;
if (is_link($next)) {
$hops = $hops + 1;
if ($hops > 40) { return __phorj_fs_err('FileSystemIoError', 'realPath', $p); }
$t = readlink($next);
if ($t === false) { return __phorj_fs_err('FileSystemIoError', 'realPath', $p); }
if (str_starts_with($t, '/')) { $cur = ''; }
array_unshift($todo, ...explode('/', $t));
continue;
}
if (!file_exists($next)) {
return __phorj_fs_err(($cur !== '' && is_dir($cur) && !is_executable($cur)) ? 'PermissionDenied' : 'NotFound', 'realPath', $p);
}
if (count($todo) > 0 && !is_dir($next)) { return __phorj_fs_err('NotADirectory', 'realPath', $p); }
$cur = $next;
}
return __phorj_fs_err('FileSystemIoError', 'realPath', $p);
}"#;
