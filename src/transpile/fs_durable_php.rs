//! PHP transpiler — the twins of the durable file verbs (R3: DEC-652, DEC-711..718), emitted with the
//! other `__phorj_fs_*` helpers (`fs_php.rs`, gated by `uses_fs`). Each mirrors `src/native/fs_durable.rs`
//! (and `lockForProcess`, `src/native/fs_lock.rs`) step for step, with the SAME pre-checks so the
//! `<<Kind>>` marker agrees; the kind of a call that failed is `__phorj_fs_why`'s. Ladder case 1 throughout: PHP
//! has `fopen('x')` (O_EXCL), `fsync` (8.1+), `rename`, `lstat` and `flock`.
//!
//! `clearstatcache()` runs first in each helper: PHP caches `stat` results per request, and a verb that
//! has just created or renamed a file must not answer from a stale cache.
//!
//! Windows (`DIRECTORY_SEPARATOR === '\\'`): no folder fsync and no mode copy, as on the Rust side.
//! NOT reached by any test: an `fsync` of a folder that fails (one that may not be read is: `tests/fs_error_text.rs`)
//! and the mid-append cut-back; their Rust twins are unit-tested through seams (`src/native/fs_durable_tests.rs`).

pub(super) const FS_DURABLE_HELPERS: &str = r#"// Null, or why the folder's names are not synced. One that may not be read says it; a failed fsync says nothing.
function __phorj_fs_sync_dir($d) {
    if (DIRECTORY_SEPARATOR === '\\') { return null; }
    $h = @fopen($d, 'r');
    if ($h === false) { return rtrim('NotSynced:' . (explode(':', __phorj_fs_why(), 2)[1] ?? ''), ':'); }
    $ok = @fsync($h);
    fclose($h);
    return $ok ? null : 'NotSynced';
}
// fwrite may write less than asked: keep going until all of it is written or a call fails.
function __phorj_fs_write_all($h, $data) {
    $off = 0;
    $len = strlen($data);
    while ($off < $len) {
        $w = @fwrite($h, substr($data, $off));
        if ($w === false || $w === 0) { return false; }
        $off += $w;
    }
    return true;
}
// A temp file beside the target, written whole and fsynced; null (and nothing left) on any failure.
function __phorj_fs_temp_open($dir, $p, $mode) {
    // A temp named after the target; with a `$mode`, created private and given that mode BEFORE any
    // byte: a handle opened on a wider temp keeps reading after a chmod.
    static $n = 0;
    for ($i = 0; $i < 100; $i++) {
        $t = $dir . '/.' . basename($p) . '.tmp-' . getmypid() . '-' . ($n++);
        // `fopen('x')` follows a dangling link (see createNew): skip a name a link holds.
        if (is_link($t)) { continue; }
        if ($mode !== null) { $old = umask(0077); }
        $h = @fopen($t, 'x');
        if ($mode !== null) { umask($old); }
        if ($h !== false) {
            if ($mode !== null && !@chmod($t, $mode)) { fclose($h); @unlink($t); return null; }
            return [$t, $h];
        }
        if (!file_exists($t)) { return null; }
    }
    return null;
}
function __phorj_fs_temp_write($dir, $p, $data, $mode) {
    $o = __phorj_fs_temp_open($dir, $p, $mode);
    if ($o === null) { return null; }
    [$t, $h] = $o;
    $ok = __phorj_fs_write_all($h, $data) && @fflush($h) && @fsync($h);
    fclose($h);
    if (!$ok) { @unlink($t); return null; }
    return $t;
}
// Why no file can have the name `$p`, which PHP would fold away: it ends in `.` or `..`.
function __phorj_fs_dotted($p) {
    if (!preg_match('~(?:^|/)\.\.?/*$~D', $p)) { return null; }
    if (is_dir($p)) { return 'AlreadyExists'; }
    return file_exists(preg_replace('~/+\.\.?/*$~D', '', $p)) ? 'NotADirectory' : 'NotFound';
}
function __phorj_fs_write_atomic($path, $data) {
    $p = __phorj_path($path);
    clearstatcache();
    $dir = dirname(__phorj_fs_named($p));
    // The folder check comes first natively (`check_folder`); a folder named with a NUL is missing.
    if (str_contains($dir, "\0") || !is_dir($dir)) { return __phorj_fs_err('NotFound', 'writeAtomic', $path, $p === '' ? '' : 'its folder does not exist'); }
    if ($e = __phorj_fs_nul('writeAtomic', $path)) { return $e; }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'writeAtomic', $path, 'a folder is at this path'); }
    if ($why = __phorj_fs_dotted($p)) { return __phorj_fs_err($why, 'writeAtomic', $path); }
    $keep = DIRECTORY_SEPARATOR === '/' && file_exists($p) ? (fileperms($p) & 07777) : null;
    $t = __phorj_fs_temp_write($dir, $p, $data, $keep);
    if ($t === null) { return __phorj_fs_err(null, 'writeAtomic', $path); }
    if (!@rename($t, $p)) { @unlink($t); return __phorj_fs_err(null, 'writeAtomic', $path); }
    if ($why = __phorj_fs_sync_dir($dir)) { return __phorj_fs_err($why, 'writeAtomic', $path, 'replaced, but its folder fsync failed'); }
    return [true, null];
}
// Never overwrites, never partial: reserve the name with O_EXCL, rename the full temp onto it.
function __phorj_fs_create_new_as($op, $path, $data, $mode) {
    $p = __phorj_path($path);
    if ($mode !== null && ($e = __phorj_fs_bad_mode($op, $path, $mode))) { return $e; }
    if (DIRECTORY_SEPARATOR === '\\') { $mode = null; }
    clearstatcache();
    $dir = dirname(__phorj_fs_named($p));
    if (str_contains($dir, "\0") || !is_dir($dir)) { return __phorj_fs_err('NotFound', $op, $path, $p === '' ? '' : 'its folder does not exist'); }
    if ($e = __phorj_fs_nul($op, $path)) { return $e; }
    if ($why = __phorj_fs_dotted($p)) { return __phorj_fs_err($why, $op, $path); }
    if (str_ends_with($p, '/')) { return __phorj_fs_err('IsADirectory', $op, $path); }
    // PHP resolves the path before `open`, so `fopen($p, 'x')` on a DANGLING symlink creates the
    // link's target instead of failing (measured on 8.6). Refuse a link first, as O_EXCL does on the
    // native legs. A link made between this check and the open is not caught (PHP has no O_NOFOLLOW).
    if (is_link($p)) { return __phorj_fs_err('AlreadyExists', $op, $path); }
    if ($mode !== null) { $old = umask(0077); }
    $r = @fopen($p, 'x');
    if ($mode !== null) { umask($old); }
    if ($r === false) {
        if (file_exists($p) || is_link($p)) { return __phorj_fs_err('AlreadyExists', $op, $path); }
        return __phorj_fs_err(null, $op, $path);
    }
    fclose($r);
    $t = __phorj_fs_temp_write($dir, $p, $data, $mode);
    if ($t === null) { @unlink($p); return __phorj_fs_err(null, $op, $path); }
    if (!@rename($t, $p)) { @unlink($t); @unlink($p); return __phorj_fs_err(null, $op, $path); }
    if ($why = __phorj_fs_sync_dir($dir)) { return __phorj_fs_err($why, $op, $path, 'created, but its folder fsync failed'); }
    return [true, null];
}
// A durable copy keeping the SOURCE's mode, set on the temp before its first byte.
// `copyAtomic` replaces the target; `copyNew` reserves the name first, as `createNew` does. The checks
// run in the native order: the source, the target's folder, a folder at the target.
function __phorj_fs_copy_durable($op, $from, $to) {
    $f = __phorj_path($from);
    $t = __phorj_path($to);
    if ($e = __phorj_fs_nul($op, $from)) { return $e; }
    clearstatcache();
    if (is_dir($f)) { return __phorj_fs_err('IsADirectory', $op, $from, 'a folder is at this path'); }
    $in = __phorj_fs_open($f, 'rb');
    if (is_string($in)) { return __phorj_fs_err($in, $op, $from); }
    if (!is_file($f)) { fclose($in); return __phorj_fs_err('FileSystemIoError', $op, $from, 'not a regular file'); }
    // The mode of the OPENED source, as natively (no second path lookup); none kept on Windows.
    $mode = DIRECTORY_SEPARATOR === '/' ? (fstat($in)['mode'] & 07777) : null;
    $dir = dirname(__phorj_fs_named($t));
    if (str_contains($dir, "\0") || !is_dir($dir)) { fclose($in); return __phorj_fs_err('NotFound', $op, $to, $t === '' ? '' : 'its folder does not exist'); }
    if ($e = __phorj_fs_nul($op, $to)) { fclose($in); return $e; }
    if (is_dir($t)) { fclose($in); return __phorj_fs_err('IsADirectory', $op, $to, 'a folder is at this path'); }
    $new = $op === 'copyNew';
    $why = __phorj_fs_dotted($t) ?? ($new && str_ends_with($t, '/') ? 'IsADirectory' : null);
    if ($why) { fclose($in); return __phorj_fs_err($why, $op, $to); }
    $fail = function () use ($in, $dir, $op, $t, $to, $new) {
        if ($new) { @unlink($t); }
        return __phorj_fs_err(null, $op, $to);
    };
    if ($new) {
        // A dangling link: `fopen('x')` would create its target (as for createNew).
        if (is_link($t)) { fclose($in); return __phorj_fs_err('AlreadyExists', $op, $to); }
        $r = @fopen($t, 'x');
        if ($r === false) {
            fclose($in);
            if (file_exists($t) || is_link($t)) { return __phorj_fs_err('AlreadyExists', $op, $to); }
            return __phorj_fs_err(null, $op, $to);
        }
        fclose($r);
    }
    $o = __phorj_fs_temp_open($dir, $t, $mode);
    if ($o === null) { fclose($in); return $fail(); }
    [$tmp, $h] = $o;
    $ok = __phorj_fs_pump($in, $h) && @fflush($h) && @fsync($h);
    fclose($in);
    fclose($h);
    if (!$ok || !@rename($tmp, $t)) { @unlink($tmp); return $fail(); }
    if ($why = __phorj_fs_sync_dir($dir)) {
        return __phorj_fs_err($why, $op, $to, ($new ? 'created' : 'replaced') . ', but its folder fsync failed');
    }
    return [true, null];
}
// Appends and fsyncs, or cuts the file back to its old size; never creates the file.
function __phorj_fs_append_durable($path, $data) {
    $p = __phorj_path($path);
    $gone = 'the file does not exist (appendDurable never creates it)';
    if ($e = __phorj_fs_nul('appendDurable', $path)) { return $e; }
    clearstatcache();
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'appendDurable', $path, 'a folder is at this path'); }
    if (!file_exists($p)) {
        if (__phorj_fs_kind($why = __phorj_fs_gone($p)) !== 'NotFound') { return __phorj_fs_err($why, 'appendDurable', $path); }
        return __phorj_fs_err('NotFound', 'appendDurable', $path, $gone);
    }
    $h = @fopen($p, 'a');
    if ($h === false) { return __phorj_fs_err(null, 'appendDurable', $path); }
    $size = fstat($h)['size'];
    $ok = __phorj_fs_write_all($h, $data);
    $ok = $ok && @fflush($h) && @fsync($h);
    if (!$ok) {
        $e = __phorj_fs_err(null, 'appendDurable', $path);
        if (!(@ftruncate($h, $size) && @fsync($h))) { $e[1] .= ' (and cutting it back to ' . $size . ' bytes failed)'; }
        fclose($h);
        return $e;
    }
    fclose($h);
    return [true, null];
}
function __phorj_fs_link_info($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('linkInfo', $path)) { return $e; }
    clearstatcache(true, $p);
    $st = __phorj_fs_refused($p) ? false : @lstat($p);
    if ($st === false) { return __phorj_fs_err(__phorj_fs_gone($p, ''), 'linkInfo', $path); }
    $type = $st['mode'] & 0170000;
    $mode = DIRECTORY_SEPARATOR === '\\' ? (is_writable($p) ? 0666 : 0444) : ($st['mode'] & 07777);
    return [true, [$type === 0120000 ? 1 : 0, $type === 0100000 ? 1 : 0, $st['size'], $mode]];
}
// One lock per OS process, held until exit.
function &__phorj_fs_process_locks() {
    static $held = [];
    return $held;
}
// Whether one of the open lock files $held is the file open as $h, by whatever name it was opened.
function __phorj_fs_lock_holds($held, $h) {
    $st = fstat($h);
    foreach ($held as $k) {
        $s = fstat($k);
        if ($s['ino'] === $st['ino'] && $s['dev'] === $st['dev']) { return true; }
    }
    return false;
}
function __phorj_fs_lock_for_process($p) {
    if ($e = __phorj_fs_nul('lockForProcess', $p)) { return $e; }
    $o = __phorj_fs_lock_open($p, 'lockForProcess');
    if (!$o[0]) { return [false, $o[1]]; }
    $held = &__phorj_fs_process_locks();
    if (__phorj_fs_lock_holds($held, $o[1])) { fclose($o[1]); return [true, true]; }
    $would_block = false;
    if (!flock($o[1], LOCK_EX | LOCK_NB, $would_block)) {
        fclose($o[1]);
        if ($would_block) { return [true, false]; }
        return __phorj_fs_err('FileSystemIoError', 'lockForProcess', $p);
    }
    $held[] = $o[1];
    return [true, true];
}"#;

#[cfg(all(test, unix))]
#[path = "fs_durable_php_tests.rs"]
mod tests;
