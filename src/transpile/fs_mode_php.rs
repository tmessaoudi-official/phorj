//! PHP transpiler — the twins of the permission-bit verbs (DEC-763, `src/native/fs_mode.rs`), emitted
//! with the other `__phorj_fs_*` helpers (`fs_php.rs`, gated by `uses_fs`). Same checks in the same
//! order, so the `<<Kind>>` marker agrees. The bits are exactly those asked, whatever the umask.

pub(super) const FS_MODE_HELPERS: &str = r#"function __phorj_fs_bad_mode($op, $p, $mode) {
    if ($mode >= 0 && $mode <= 07777) { return null; }
    return [false, '<<FileSystemIoError>>Core.FileSystemModule.' . $op . ': `' . $p . '`: mode ' . $mode . ' is not between 0 and 0o7777'];
}
function __phorj_fs_set_mode($path, $mode) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_bad_mode('setMode', $path, $mode)) { return $e; }
    clearstatcache();
    if (str_contains($p, "\0") || !file_exists($p)) { return __phorj_fs_err('NotFound', 'setMode', $path); }
    if (!@chmod($p, $mode)) { return __phorj_fs_err('PermissionDenied', 'setMode', $path); }
    return [true, null];
}
function __phorj_fs_create_dir_mode($path, $mode) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_bad_mode('createDir', $path, $mode)) { return $e; }
    if ($e = __phorj_fs_nul('FileSystemIoError', 'createDir', $path)) { return $e; }
    if (strlen($p) >= PHP_MAXPATHLEN) { return __phorj_fs_err('FileSystemIoError', 'createDir', $path); }
    if ($p === '') { return [false, '<<FileSystemIoError>>Core.FileSystemModule.createDir: ``: the path is empty']; }
    clearstatcache();
    [$q, $made, $why] = __phorj_fs_undot($p, fn($a) => __phorj_fs_create_dir_mode($a, $mode));
    if ($why) { return __phorj_fs_err($why, 'createDir', $path); }
    $unix = DIRECTORY_SEPARATOR === '/';
    $missing = [];
    for ($d = __phorj_fs_whole($q); !is_dir($d); $d = dirname($d)) {
        if (file_exists($d)) { return __phorj_fs_err($missing === [] || $made ? 'AlreadyExists' : 'NotADirectory', 'createDir', $path); }
        array_unshift($missing, $d);
        // The root may be hidden (`open_basedir`) or a drive that is not there.
        if (dirname($d) === $d) { break; }
    }
    if ($missing === []) {
        clearstatcache();
        $has = fileperms($q) & 07777;
        if ($unix && ($has & 0777 & ~$mode) !== 0) { return __phorj_fs_err('AlreadyExists', 'createDir', $path); }
        return [true, null];
    }
    $last = end($missing);
    foreach ($missing as $d) {
        $why = __phorj_fs_mkdir($d, $mode);
        if (!$why) {
            if (!$unix || @chmod($d, $mode)) { continue; }
            return __phorj_fs_err('PermissionDenied', 'createDir', $path);
        }
        if (is_dir($d)) {
            clearstatcache();
            if ($d !== $last || !$unix || (fileperms($q) & 0777 & ~$mode) === 0) { continue; }
            return __phorj_fs_err('AlreadyExists', 'createDir', $path);
        }
        return __phorj_fs_err($why, 'createDir', $path);
    }
    return [true, null];
}"#;
