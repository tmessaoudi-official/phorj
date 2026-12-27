//! PHP transpiler — the folder verbs (`createDir`, `removeDir`, `removeDirAll`, `listDir`, `walk`), emitted
//! with the other `__phorj_fs_*` helpers (`fs_php.rs`, gated by `uses_fs`).

pub(super) const FS_DIR_HELPERS: &str = r#"// `mkdir`: null when it is made, else why not, as the native legs name it, from the system's own words.
function __phorj_fs_mkdir($d, $mode = 0777) {
    // A thread-safe PHP follows a dead link itself and would make what it names.
    if (PHP_ZTS && is_link($d) && !file_exists($d)) { return 'AlreadyExists'; }
    if (PHP_ZTS && __phorj_fs_loops(dirname($d))) { return 'FileSystemIoError:Too many levels of symbolic links'; }
    error_clear_last();
    return @mkdir($d, $mode) ? null : __phorj_fs_why();
}
// Whether the link `$l` leads back to itself, as the system decides: after 40 links.
function __phorj_fs_loops($l) {
    for ($n = 0; $n <= 40; $n++) {
        if (!is_link($l)) { return false; }
        $to = readlink($l);
        $l = str_starts_with($to, '/') ? $to : dirname($l) . '/' . $to;
    }
    return true;
}
// A thread-safe PHP drops `a/..` from a path before the system sees it, so `a` would not be made. There
// each `..` goes once the folder before it is there. The path left, whether a folder was made, and why
// one could not be.
function __phorj_fs_undot($p, $make) {
    $made = false;
    while (PHP_ZTS && DIRECTORY_SEPARATOR === '/' && preg_match('~(?:\A|/)\.\.(?=/|\z)~', $p, $m, PREG_OFFSET_CAPTURE)) {
        [$dots, $at] = $m[0];
        $a = $at > 0 ? substr($p, 0, $at) : ($dots === '..' ? '.' : '/');
        if (!is_dir($a)) {
            $r = $make($a);
            if (!$r[0]) {
                preg_match('/<<([^>]+)>>/', $r[1], $k);
                $why = __phorj_fs_kind($k[1]);
                if ($made && $why === 'NotADirectory') { return [$p, $made, 'AlreadyExists']; }
                if (!$made && $why === 'AlreadyExists' && file_exists($a)) { return [$p, $made, 'NotADirectory']; }
                return [$p, $made, $k[1]];
            }
            $made = true;
        }
        $real = realpath($a);
        if ($real === false) { break; }
        $p = dirname($real) . substr($p, $at + strlen($dots));
    }
    return [$p, $made, null];
}
// `a//b/./` is `a/b`.
function __phorj_fs_whole($p) {
    $p = preg_replace('~/+(\./+)*(\.\z)?~', '/', $p);
    return $p === '/' ? $p : rtrim($p, '/');
}
function __phorj_fs_create_dir($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('createDir', $path)) { return $e; }
    if (strlen($p) >= PHP_MAXPATHLEN) { return __phorj_fs_err('FileSystemIoError:File name too long', 'createDir', $path); }
    if ($p === '') { return __phorj_fs_err('FileSystemIoError', 'createDir', $path, 'the path is empty'); }
    clearstatcache();
    [$q, $made, $why] = __phorj_fs_undot($p, __phorj_fs_create_dir(...));
    if ($why) { return __phorj_fs_err($why, 'createDir', $path); }
    // Up to the first folder that is there or can be made, as `create_dir_all` does. One at a time:
    // `mkdir`'s own recursion drops `a/..` instead of making `a`.
    $missing = [];
    for ($d = __phorj_fs_whole($q); $why = __phorj_fs_mkdir($d); $d = $up) {
        if (is_dir($d)) { break; }
        // What is there decides, not the words: they follow the locale.
        $up = dirname($d);
        if (file_exists($d)) { $why = $missing === [] || $made ? 'AlreadyExists' : 'NotADirectory'; }
        elseif (!is_link($d) && !is_dir($up) && $up !== $d && (__phorj_fs_kind($why) === 'NotFound' || !is_link($up))) {
            array_unshift($missing, $d);
            continue;
        }
        return __phorj_fs_err($why, 'createDir', $path);
    }
    foreach ($missing as $d) {
        $why = __phorj_fs_mkdir($d);
        if ($why && !is_dir($d)) { return __phorj_fs_err($why, 'createDir', $path); }
    }
    return [true, null];
}
function __phorj_fs_rmdir($p) { return !__phorj_fs_refused($p, '\.') && @rmdir($p); }
function __phorj_fs_remove_dir($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('removeDir', $path)) { return $e; }
    return __phorj_fs_rmdir($p) ? [true, null] : __phorj_fs_err(null, 'removeDir', $path);
}
// The names in a folder, sorted by their bytes; null when it cannot be listed.
function __phorj_fs_names($d) {
    $names = $d === '' ? false : @scandir($d, SCANDIR_SORT_NONE);
    if ($names === false) { return null; }
    $names = array_values(array_diff($names, ['.', '..']));
    sort($names, SORT_STRING);
    return $names;
}
function __phorj_fs_rmrf($p) {
    $names = __phorj_fs_names($p);
    if ($names === null) { return false; }
    foreach ($names as $n) {
        // `http:/` and a name make `http://name`.
        $c = __phorj_path($p . '/' . $n);
        if (!(is_dir($c) && !is_link($c) ? __phorj_fs_rmrf($c) : @unlink($c))) { return false; }
    }
    return __phorj_fs_rmdir($p);
}
function __phorj_fs_remove_dir_all($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('removeDirAll', $path)) { return $e; }
    // The root, the current folder or one above a folder it names, however it is spelled.
    if (in_array(basename(__phorj_fs_named($p)), ['', '.', '..'], true)) {
        return __phorj_fs_err('PermissionDenied', 'removeDirAll', $path, 'refused, it is the root, the current folder or one above');
    }
    // A link is removed itself, never what it leads to.
    $ok = is_link($p) ? @unlink($p) : __phorj_fs_rmrf($p);
    return $ok ? [true, null] : __phorj_fs_err(__phorj_fs_blocked($p), 'removeDirAll', $path);
}
function __phorj_fs_list_dir($path) {
    if ($e = __phorj_fs_nul('listDir', $path)) { return $e; }
    $p = __phorj_path($path);
    $names = __phorj_fs_names($p);
    return $names === null ? __phorj_fs_err(__phorj_fs_blocked($p), 'listDir', $path) : [true, $names];
}
// Whether every folder could be listed.
function __phorj_fs_walk_into($dir, $rel, &$out, &$seen) {
    $names = __phorj_fs_names($dir);
    if ($names === null) { return false; }
    foreach ($names as $n) {
        $child = $rel === '' ? $n : $rel . '/' . $n;
        $path = __phorj_path($dir . '/' . $n);
        if (!is_dir($path)) { $out[] = $child; continue; }
        $real = realpath($path);
        if (isset($seen[$real])) { continue; }
        $seen[$real] = true;
        if (!__phorj_fs_walk_into($path, $child, $out, $seen)) { return false; }
    }
    return true;
}
function __phorj_fs_walk($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('walk', $path)) { return $e; }
    $out = [];
    $seen = [realpath($p) => true];
    if (!__phorj_fs_walk_into($p, '', $out, $seen)) { return __phorj_fs_err(__phorj_fs_blocked($p), 'walk', $path); }
    sort($out, SORT_STRING);
    return [true, $out];
}"#;
