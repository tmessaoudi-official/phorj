//! PHP transpiler — the twins of the permission-bit verbs (DEC-763, `src/native/fs_mode.rs`), emitted
//! with the other `__phorj_fs_*` helpers (`fs_php.rs`, gated by `uses_fs`). Same checks in the same
//! order, so the `<<Kind>>` marker agrees. The bits are exactly those asked, whatever the umask.

pub(super) const FS_MODE_HELPERS: &str = r#"function __phorj_fs_bad_mode($op, $p, $mode) {
    if ($mode >= 0 && $mode <= 07777) { return null; }
    return __phorj_fs_err('FileSystemIoError', $op, $p, 'mode ' . $mode . ' is not between 0 and 0o7777');
}
function __phorj_fs_set_mode($path, $mode) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_bad_mode('setMode', $path, $mode)) { return $e; }
    if ($e = __phorj_fs_nul('setMode', $path)) { return $e; }
    return @chmod($p, $mode) ? [true, null] : __phorj_fs_err(__phorj_fs_blocked($p), 'setMode', $path);
}
// The answer for a folder that is there already: kept when it is no wider than `$mode`.
function __phorj_fs_keep($d, $path, $mode) {
    clearstatcache();
    $has = fileperms($d) & 07777;
    if (DIRECTORY_SEPARATOR === '\\' || ($has & 0777 & ~$mode) === 0) { return [true, null]; }
    return __phorj_fs_err('AlreadyExists', 'createDir', $path,
        sprintf('the folder is there with wider permissions (0o%o) than asked (0o%o)', $has, $mode));
}
function __phorj_fs_create_dir_mode($path, $mode) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_bad_mode('createDir', $path, $mode)) { return $e; }
    if ($e = __phorj_fs_nul('createDir', $path)) { return $e; }
    if (strlen($p) >= PHP_MAXPATHLEN) { return __phorj_fs_err('FileSystemIoError:File name too long', 'createDir', $path); }
    if ($p === '') { return __phorj_fs_err('FileSystemIoError', 'createDir', $path, 'the path is empty'); }
    clearstatcache();
    [$q, $made, $why] = __phorj_fs_undot($p, fn($a) => __phorj_fs_create_dir_mode($a, $mode));
    // Without the system's words, the reason is a file this helper found itself.
    if ($why) { return __phorj_fs_err($why, 'createDir', $path, str_contains($why, ':') ? '' : 'a file is in the way'); }
    $unix = DIRECTORY_SEPARATOR === '/';
    $missing = [];
    for ($d = __phorj_fs_whole($q); !is_dir($d); $d = dirname($d)) {
        if (file_exists($d)) {
            return __phorj_fs_err($missing === [] || $made ? 'AlreadyExists' : 'NotADirectory', 'createDir', $path, $made ? '' : 'a file is in the way');
        }
        array_unshift($missing, $d);
        // The root may be hidden (`open_basedir`) or a drive that is not there.
        if (dirname($d) === $d) { break; }
    }
    if ($missing === []) { return __phorj_fs_keep($q, $path, $mode); }
    $last = end($missing);
    foreach ($missing as $d) {
        $why = __phorj_fs_mkdir($d, $mode);
        if (!$why) {
            if (!$unix || @chmod($d, $mode)) { continue; }
            return __phorj_fs_err(null, 'createDir', $path);
        }
        if (is_dir($d)) {
            if ($d !== $last) { continue; }
            return __phorj_fs_keep($q, $path, $mode);
        }
        return __phorj_fs_err($why, 'createDir', $path);
    }
    return [true, null];
}"#;
