//! PHP transpiler — the `__phorj_fs_*` runtime helpers (DEC-313), gated by `uses_fs`.
//!
//! Each helper mirrors one `Core.Native.FileSystem` native (`src/native/fs.rs`) and returns a
//! 2-tuple `[ok, payload]`; the CALL SITE wraps it into the `FileSystemResult` enum (`new Ok(...)`
//! / `new Err(...)`) so the class references bind in the caller's namespace context (the DEC-313 R1
//! risk — a global helper's `new Ok` could bind the wrong class in a namespaced program).
//!
//! Error contract (DEC-313 ruling): the `<<Kind>>` marker IS the byte-identity contract — the 7-way
//! taxonomy is reconstructed with explicit PRE-CHECKS (PHP builtins expose no ErrorKind); the
//! message tail after the marker is OUT-OF-CONTRACT (Rust embeds raw OS errno text there). The
//! three kind reconstructions pinned by `tests/fs.rs` (NotFound / DirNotEmpty / PermissionDenied)
//! are exact; the rest classify best-effort with `FileSystemIoError` as the catch-all, exactly like
//! the Rust `classify()` wildcard arm. A full disk (DEC-742) is read from the warning the failed write
//! left (`__phorj_fs_err`); every call site clears the last error first, so a stale one never counts.
//! Listings sort byte-wise (`SORT_STRING` ≡ Rust `sort()`).

use super::*;

impl Transpiler {
    pub(super) fn emit_fs_helpers(&mut self) {
        if !self.gates.uses_fs {
            return;
        }
        for line in FS_HELPERS.lines() {
            self.line(line);
        }
        for line in super::fs_durable_php::FS_DURABLE_HELPERS.lines() {
            self.line(line);
        }
        for line in super::fs_mode_php::FS_MODE_HELPERS.lines() {
            self.line(line);
        }
        for line in super::fs_real_path_php::FS_REAL_PATH_HELPER.lines() {
            self.line(line);
        }
    }
}

/// The helper bodies as literal PHP (no interpolation — simpler to keep in sync with `fs.rs`).
const FS_HELPERS: &str = r#"function __phorj_fs_err($kind, $op, $p) {
    $e = error_get_last();
    if ($kind === 'FileSystemIoError' && $e !== null && str_contains($e['message'], 'No space left on device')) { $kind = 'NoSpace'; }
    return [false, '<<' . $kind . '>>Core.FileSystemModule.' . $op . ': `' . $p . '`'];
}
// A path holding a NUL byte: every PHP path builtin throws `ValueError` there, where the native legs'
// `std::fs` returns an `InvalidInput` error (`FileSystemIoError`). Each path helper runs this check
// where a NUL first matters natively (after a missing source or a missing folder, which a folder named
// with a NUL is), so the leg answers as the native ones do.
function __phorj_fs_nul($kind, $op, ...$ps) {
    foreach ($ps as $p) { if (str_contains($p, "\0")) { return __phorj_fs_err($kind, $op, $ps[0]); } }
    return null;
}
function __phorj_fs_read_text($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'readText', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'readText', $p); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'readText', $p); }
    $t = @file_get_contents($p);
    if ($t === false) { return __phorj_fs_err('FileSystemIoError', 'readText', $p); }
    if (!preg_match('//u', $t)) { return __phorj_fs_err('FileSystemIoError', 'readText', $p); }
    return [true, $t];
}
// The streaming-lines twin. Ladder case 1: PHP has `fgets`, so the mapping is faithful and
// no `E-TRANSPILE-*` quarantine is needed. Mirrors `native::fs_lines` exactly, including the two
// properties the prelude depends on: the chunk KEEPS its terminators (so the caller's byte-offset
// advance is exact) and it never ends mid-line (so the caller never stitches).
function __phorj_fs_read_lines_chunk($p, $off) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'lines', $p)) { return $e; }
    if ($off < 0) { return [false, '<<FileSystemIoError>>Core.FileSystemModule.lines: `' . $p . '`: negative offset ' . $off]; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'lines', $p); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'lines', $p); }
    $h = @fopen($p, 'rb');
    if ($h === false) { return __phorj_fs_err('FileSystemIoError', 'lines', $p); }
    if (fseek($h, $off) !== 0) { fclose($h); return __phorj_fs_err('FileSystemIoError', 'lines', $p); }
    $buf = '';
    while (strlen($buf) < 65536) {
        $r = fread($h, 65536 - strlen($buf));
        if ($r === false || $r === '') { break; }
        $buf .= $r;
    }
    // Stopped mid-line: `fgets` continues from the current position to the next newline (inclusive) or
    // EOF, which is precisely the Rust side's byte-at-a-time extension.
    if ($buf !== '' && substr($buf, -1) !== "\n") {
        $rest = fgets($h);
        if ($rest !== false) { $buf .= $rest; }
    }
    fclose($h);
    if ($buf === '') { return [true, null]; }
    // Same UTF-8 gate as `readText` — a chunk ends on a line boundary, so invalid UTF-8 here is real
    // file content, not a split multi-byte sequence.
    if (!preg_match('//u', $buf)) { return __phorj_fs_err('FileSystemIoError', 'lines', $p); }
    return [true, $buf];
}
// The native-driven line reader's twin. Ladder case 1: PHP's `fgets` on an already-open
// handle IS the faithful mapping, and it is the very loop phorj was measured 4x slower than — so the
// PHP leg here is idiomatic rather than a workaround.
//
// Terminator rules mirror `__phorj_fs_split_lines` exactly (strip one trailing "\n", then a preceding
// "\r"), because the two APIs must agree on every file shape. `fgets` returns the line WITH its
// terminator, and returns the final unterminated line too, so a file with no trailing newline needs no
// special case on either side.
function __phorj_fs_for_each_line($p, $fn) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'forEachLine', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'forEachLine', $p); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'forEachLine', $p); }
    $h = @fopen($p, 'rb');
    if ($h === false) { return __phorj_fs_err('FileSystemIoError', 'forEachLine', $p); }
    while (($l = fgets($h)) !== false) {
        if (substr($l, -1) === "\n") {
            $l = substr($l, 0, -1);
            if (substr($l, -1) === "\r") { $l = substr($l, 0, -1); }
        }
        // Same UTF-8 gate the other readers apply, per LINE: a line is a whole number of characters,
        // so invalid UTF-8 here is real file content rather than a split multi-byte sequence.
        if (!preg_match('//u', $l)) { fclose($h); return __phorj_fs_err('FileSystemIoError', 'forEachLine', $p); }
        // A `throw` from the closure unwinds straight through — `fclose` would be skipped, so the
        // handle is closed by PHP's refcount at scope exit. That matches the Rust side, where the
        // `File` is dropped on the early return.
        $fn($l);
    }
    fclose($h);
    return [true, null];
}
// The chunk-splitter twin. Mirrors `native::fs_lines::split_lines_inner` rule for rule:
// split on "\n", drop the trailing empty element the final terminator leaves, strip a "\r" before a "\n".
function __phorj_fs_split_lines($chunk) {
    $parts = explode("\n", $chunk);
    if (end($parts) === '') { array_pop($parts); }
    $ended = substr($chunk, -1) === "\n" ? count($parts) : count($parts) - 1;
    $out = [];
    foreach ($parts as $i => $l) {
        $out[] = ($i < $ended && substr($l, -1) === "\r") ? substr($l, 0, -1) : $l;
    }
    return $out;
}
function __phorj_fs_read_bytes($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'readBytes', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'readBytes', $p); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'readBytes', $p); }
    $t = @file_get_contents($p);
    if ($t === false) { return __phorj_fs_err('FileSystemIoError', 'readBytes', $p); }
    return [true, $t];
}
function __phorj_fs_put($p, $c, $append, $op) {
    if ($e = __phorj_fs_nul('FileSystemIoError', $op, $p)) { return $e; }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', $op, $p); }
    $d = dirname($p);
    if (!is_dir($d)) { return __phorj_fs_err('NotFound', $op, $p); }
    if ((file_exists($p) && !is_writable($p)) || (!file_exists($p) && !is_writable($d))) {
        return __phorj_fs_err('PermissionDenied', $op, $p);
    }
    $r = @file_put_contents($p, $c, $append ? FILE_APPEND : 0);
    if ($r === false) { return __phorj_fs_err('FileSystemIoError', $op, $p); }
    return [true, null];
}
function __phorj_fs_copy_bytes($f, $t) {
    $in = is_file($f) ? @fopen($f, 'rb') : false;
    if ($in === false) { return false; }
    $old = umask(0077); $out = @fopen($t, 'wb'); umask($old);
    if ($out === false) { fclose($in); return false; }
    // Only a regular target takes the mode, as natively (`std::fs::copy` leaves `/dev/null` alone).
    clearstatcache(true, $t);
    $ok = DIRECTORY_SEPARATOR === '\\' || !is_file($t) || @chmod($t, fileperms($f) & 07777);
    $n = $ok ? @stream_copy_to_stream($in, $out) : false;
    fclose($in);
    return (fclose($out) && $n !== false) ? $n : false;
}
function __phorj_fs_copy($f, $t) {
    // `std::fs::copy` opens the source first, so a missing source answers before a NUL target.
    if ($e = __phorj_fs_nul('FileSystemIoError', 'copy', $f)) { return $e; }
    if (!file_exists($f)) { return __phorj_fs_err('NotFound', 'copy', $f); }
    if ($e = __phorj_fs_nul('FileSystemIoError', 'copy', $f, $t)) { return $e; }
    if (is_dir($f)) { return __phorj_fs_err('IsADirectory', 'copy', $f); }
    // The native legs' order (`std::fs::copy`): open the target with no group or other access, set the
    // source's mode, THEN write, so a private file is never readable through its copy. PHP's `copy`
    // keeps no mode, and a `chmod` after it leaves the bytes readable in between.
    if (__phorj_fs_copy_bytes($f, $t) === false) { return __phorj_fs_err('FileSystemIoError', 'copy', $f); }
    return [true, null];
}
function __phorj_fs_move($f, $t) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'move', $f, $t)) { return $e; }
    if (!file_exists($f)) { return __phorj_fs_err('NotFound', 'move', $f); }
    if (@rename($f, $t) === false) { return __phorj_fs_err('FileSystemIoError', 'move', $f); }
    return [true, null];
}
function __phorj_fs_delete($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'delete', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'delete', $p); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'delete', $p); }
    if (!is_writable(dirname($p))) { return __phorj_fs_err('PermissionDenied', 'delete', $p); }
    if (@unlink($p) === false) { return __phorj_fs_err('FileSystemIoError', 'delete', $p); }
    return [true, null];
}
function __phorj_fs_size($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'size', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'size', $p); }
    $s = @filesize($p);
    if ($s === false) { return __phorj_fs_err('FileSystemIoError', 'size', $p); }
    return [true, $s];
}
// `mkdir`: null when it is made, else why not, as the native legs name it. PHP gives the system's own
// words, and only to the error handler: the one of the application would take them.
function __phorj_fs_mkdir($d, $mode = 0777) {
    // A thread-safe PHP follows a dead link itself and would make what it names.
    if (PHP_ZTS && is_link($d) && !file_exists($d)) { return 'AlreadyExists'; }
    if (PHP_ZTS && __phorj_fs_loops(dirname($d))) { return 'FileSystemIoError'; }
    $why = '';
    set_error_handler(function ($level, $text) use (&$why) { $why = $text; return true; });
    try { $made = mkdir($d, $mode); } finally { restore_error_handler(); }
    return $made ? null : [
        'File exists' => 'AlreadyExists', 'No such file or directory' => 'NotFound',
        'Not a directory' => 'NotADirectory', 'Permission denied' => 'PermissionDenied',
        'Operation not permitted' => 'PermissionDenied', 'No space left on device' => 'NoSpace',
    ][substr($why, 9)] ?? 'FileSystemIoError';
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
                preg_match('/<<(\w+)>>/', $r[1], $k);
                if ($made && $k[1] === 'NotADirectory') { $k[1] = 'AlreadyExists'; }
                elseif (!$made && $k[1] === 'AlreadyExists' && file_exists($a)) { $k[1] = 'NotADirectory'; }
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
function __phorj_fs_create_dir($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'createDir', $p)) { return $e; }
    if (strlen($p) >= PHP_MAXPATHLEN) { return __phorj_fs_err('FileSystemIoError', 'createDir', $p); }
    if ($p === '') { return [false, '<<FileSystemIoError>>Core.FileSystemModule.createDir: ``: the path is empty']; }
    clearstatcache();
    [$q, $made, $why] = __phorj_fs_undot($p, __phorj_fs_create_dir(...));
    if ($why) { return __phorj_fs_err($why, 'createDir', $p); }
    // Up to the first folder that is there or can be made, as `create_dir_all` does. One at a time:
    // `mkdir`'s own recursion drops `a/..` instead of making `a`.
    $missing = [];
    for ($d = __phorj_fs_whole($q); $why = __phorj_fs_mkdir($d); $d = $up) {
        if (is_dir($d)) { break; }
        // What is there decides, not the words: they follow the locale.
        $up = dirname($d);
        if (file_exists($d)) { $why = $missing === [] || $made ? 'AlreadyExists' : 'NotADirectory'; }
        elseif (!is_link($d) && !is_dir($up) && $up !== $d && ($why === 'NotFound' || !is_link($up))) {
            array_unshift($missing, $d);
            continue;
        }
        return __phorj_fs_err($why, 'createDir', $p);
    }
    foreach ($missing as $d) {
        $why = __phorj_fs_mkdir($d);
        if ($why && !is_dir($d)) { return __phorj_fs_err($why, 'createDir', $p); }
    }
    return [true, null];
}
function __phorj_fs_remove_dir($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'removeDir', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'removeDir', $p); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'removeDir', $p); }
    if (count(scandir($p)) > 2) { return __phorj_fs_err('DirNotEmpty', 'removeDir', $p); }
    if (@rmdir($p) === false) { return __phorj_fs_err('FileSystemIoError', 'removeDir', $p); }
    return [true, null];
}
function __phorj_fs_rmrf($p) {
    foreach (array_diff(scandir($p), ['.', '..']) as $n) {
        $c = $p . '/' . $n;
        if (is_dir($c) && !is_link($c)) { if (!__phorj_fs_rmrf($c)) { return false; } }
        elseif (@unlink($c) === false) { return false; }
    }
    return @rmdir($p) !== false;
}
function __phorj_fs_remove_dir_all($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'removeDirAll', $p)) { return $e; }
    if ($p === '/' || $p === '.' || $p === '..' || $p === '') {
        return __phorj_fs_err('PermissionDenied', 'removeDirAll', $p);
    }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'removeDirAll', $p); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'removeDirAll', $p); }
    if (!__phorj_fs_rmrf($p)) { return __phorj_fs_err('FileSystemIoError', 'removeDirAll', $p); }
    return [true, null];
}
function __phorj_fs_list_dir($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'listDir', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'listDir', $p); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'listDir', $p); }
    $names = array_values(array_diff(scandir($p), ['.', '..']));
    sort($names, SORT_STRING);
    return [true, $names];
}
function __phorj_fs_walk_into($dir, $rel, &$out, &$seen) {
    $names = array_values(array_diff(scandir($dir), ['.', '..']));
    sort($names, SORT_STRING);
    foreach ($names as $n) {
        $child = $rel === '' ? $n : $rel . '/' . $n;
        $path = $dir . '/' . $n;
        if (is_dir($path)) {
            $real = realpath($path);
            if (!isset($seen[$real])) { $seen[$real] = true; __phorj_fs_walk_into($path, $child, $out, $seen); }
        }
        else { $out[] = $child; }
    }
}
function __phorj_fs_walk($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'walk', $p)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'walk', $p); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'walk', $p); }
    $out = [];
    $seen = [realpath($p) => true];
    __phorj_fs_walk_into($p, '', $out, $seen);
    sort($out, SORT_STRING);
    return [true, $out];
}
// Advisory locking — the twin of `src/native/fs_lock.rs`. PHP flock and the Rust side take the
// same kind of advisory OS lock, and each blocks the other reproducibly, so a phorj program and the PHP
// it transpiles to contend for one and the same lock. Ticket semantics are pinned to the Rust side:
// tickets start at 1, and 0 means not-acquired for the try form. The handle must stay in a table for the
// whole hold — letting it fall out of scope would close it and release early, which is the same reason
// the Rust side keeps its file in a slab.
function &__phorj_fs_locks() {
    static $locks = [];
    return $locks;
}
function __phorj_fs_lock_open($p, $op) {
    $h = @fopen($p, 'c+');
    if ($h === false) {
        if (file_exists($p) && !is_readable($p)) { return [false, __phorj_fs_err('PermissionDenied', $op, $p)[1]]; }
        if (is_dir($p)) { return [false, __phorj_fs_err('IsADirectory', $op, $p)[1]]; }
        return [false, __phorj_fs_err('FileSystemIoError', $op, $p)[1]];
    }
    return [true, $h];
}
function __phorj_fs_lock_store($h) {
    $locks = &__phorj_fs_locks();
    static $next = 1;
    $t = $next++;
    $locks[$t] = $h;
    return $t;
}
function __phorj_fs_lock_acquire($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'withLock', $p)) { return $e; }
    $o = __phorj_fs_lock_open($p, 'withLock');
    if (!$o[0]) { return [false, $o[1]]; }
    if (__phorj_fs_lock_holds(__phorj_fs_process_locks(), $o[1])) { fclose($o[1]); return [false, 'Core.FileSystemModule.withLock: `' . $p . '`: this process holds it until exit (lockForProcess)']; }
    // Waiting for a lock this program holds would never end.
    if (__phorj_fs_lock_holds(__phorj_fs_locks(), $o[1])) { fclose($o[1]); return [false, 'Core.FileSystemModule.withLock: `' . $p . '`: this program already holds the lock and cannot release it while it waits']; }
    if (!flock($o[1], LOCK_EX)) { fclose($o[1]); return __phorj_fs_err('FileSystemIoError', 'withLock', $p); }
    return [true, __phorj_fs_lock_store($o[1])];
}
function __phorj_fs_lock_try_acquire($p) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'tryWithLock', $p)) { return $e; }
    $o = __phorj_fs_lock_open($p, 'tryWithLock');
    if (!$o[0]) { return [false, $o[1]]; }
    if (__phorj_fs_lock_holds(__phorj_fs_process_locks(), $o[1])) { fclose($o[1]); return [false, 'Core.FileSystemModule.tryWithLock: `' . $p . '`: this process holds it until exit (lockForProcess)']; }
    $would_block = false;
    if (!flock($o[1], LOCK_EX | LOCK_NB, $would_block)) {
        fclose($o[1]);
        // Contention is the answer the caller asked for (0), not an error; anything else is real I/O
        // trouble and must surface as a typed error — the same split as Rust's `TryLockError`.
        if ($would_block) { return [true, 0]; }
        return __phorj_fs_err('FileSystemIoError', 'tryWithLock', $p);
    }
    return [true, __phorj_fs_lock_store($o[1])];
}
function __phorj_fs_lock_release($t) {
    $locks = &__phorj_fs_locks();
    if (isset($locks[$t])) {
        @flock($locks[$t], LOCK_UN);
        @fclose($locks[$t]);
        unset($locks[$t]);
    }
    // Idempotent, and never an error: `FileLock.close()` must not throw (see `E-USING-CLOSE-THROWS`).
    return [true, true];
}"#;
