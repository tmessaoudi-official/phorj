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
//! left (`__phorj_fs_err`); `__phorj_fs_run` clears the last error first, so a stale one never counts.
//! Listings sort byte-wise (`SORT_STRING` ≡ Rust `sort()`).

use super::*;

impl Transpiler {
    pub(super) fn emit_fs_helpers(&mut self) {
        if self.gates.uses_path {
            for line in PATH_HELPER.lines() {
                self.line(line);
            }
        }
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

/// PHP opens a stream for a name such as `php://memory` or `data:x`, where the native legs name a file.
/// Such a name is always relative, so `./` in front says the same file. One letter is a Windows drive.
const PATH_HELPER: &str = r#"// The file a name is, never the stream PHP would open for it.
function __phorj_path($p) {
    return preg_match('~^([a-z0-9+.-]{2,}://|data:)~i', $p) ? './' . $p : $p;
}"#;

/// The helper bodies as literal PHP (no interpolation — simpler to keep in sync with `fs.rs`).
const FS_HELPERS: &str = r#"function __phorj_fs_err($kind, $op, $p) {
    $e = error_get_last();
    if ($kind === 'FileSystemIoError' && $e !== null && str_contains($e['message'], 'No space left on device')) { $kind = 'NoSpace'; }
    return [false, '<<' . $kind . '>>Core.FileSystemModule.' . $op . ': `' . $p . '`'];
}
// Runs a helper on PHP's own error handling: an error handler of the application would take the text
// `__phorj_fs_err` reads, or throw for a warning the helper silences.
function __phorj_fs_run($helper, ...$args) {
    error_clear_last();
    set_error_handler(fn() => false);
    try { return $helper(...$args); } finally { restore_error_handler(); }
}
// A path holding a NUL byte: every PHP path builtin throws `ValueError` there, where the native legs'
// `std::fs` returns an `InvalidInput` error (`FileSystemIoError`). Each path helper runs this check
// where a NUL first matters natively (after a missing source or a missing folder, which a folder named
// with a NUL is), so the leg answers as the native ones do.
function __phorj_fs_nul($kind, $op, ...$ps) {
    foreach ($ps as $p) { if (str_contains($p, "\0")) { return __phorj_fs_err($kind, $op, $ps[0]); } }
    return null;
}
function __phorj_fs_read_text($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'readText', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'readText', $path); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'readText', $path); }
    $t = @file_get_contents($p);
    if ($t === false) { return __phorj_fs_err('FileSystemIoError', 'readText', $path); }
    if (!preg_match('//u', $t)) { return __phorj_fs_err('FileSystemIoError', 'readText', $path); }
    return [true, $t];
}
// The streaming-lines twin. Ladder case 1: PHP has `fgets`, so the mapping is faithful and
// no `E-TRANSPILE-*` quarantine is needed. Mirrors `native::fs_lines` exactly, including the two
// properties the prelude depends on: the chunk KEEPS its terminators (so the caller's byte-offset
// advance is exact) and it never ends mid-line (so the caller never stitches).
function __phorj_fs_read_lines_chunk($path, $off) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'lines', $path)) { return $e; }
    if ($off < 0) { return [false, '<<FileSystemIoError>>Core.FileSystemModule.lines: `' . $path . '`: negative offset ' . $off]; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'lines', $path); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'lines', $path); }
    $h = @fopen($p, 'rb');
    if ($h === false) { return __phorj_fs_err('FileSystemIoError', 'lines', $path); }
    if (fseek($h, $off) !== 0) { fclose($h); return __phorj_fs_err('FileSystemIoError', 'lines', $path); }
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
    if (!preg_match('//u', $buf)) { return __phorj_fs_err('FileSystemIoError', 'lines', $path); }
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
function __phorj_fs_for_each_line($path, $fn) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'forEachLine', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'forEachLine', $path); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'forEachLine', $path); }
    error_clear_last();
    $h = @fopen($p, 'rb');
    if ($h === false) { return __phorj_fs_err('FileSystemIoError', 'forEachLine', $path); }
    while (($l = fgets($h)) !== false) {
        if (substr($l, -1) === "\n") {
            $l = substr($l, 0, -1);
            if (substr($l, -1) === "\r") { $l = substr($l, 0, -1); }
        }
        // Same UTF-8 gate the other readers apply, per LINE: a line is a whole number of characters,
        // so invalid UTF-8 here is real file content rather than a split multi-byte sequence.
        if (!preg_match('//u', $l)) { fclose($h); return __phorj_fs_err('FileSystemIoError', 'forEachLine', $path); }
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
function __phorj_fs_read_bytes($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'readBytes', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'readBytes', $path); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'readBytes', $path); }
    $t = @file_get_contents($p);
    if ($t === false) { return __phorj_fs_err('FileSystemIoError', 'readBytes', $path); }
    return [true, $t];
}
function __phorj_fs_put($path, $c, $append, $op) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', $op, $path)) { return $e; }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', $op, $path); }
    $d = dirname($p);
    if (!is_dir($d)) { return __phorj_fs_err('NotFound', $op, $path); }
    if ((file_exists($p) && !is_writable($p)) || (!file_exists($p) && !is_writable($d))) {
        return __phorj_fs_err('PermissionDenied', $op, $path);
    }
    $r = @file_put_contents($p, $c, $append ? FILE_APPEND : 0);
    if ($r === false) { return __phorj_fs_err('FileSystemIoError', $op, $path); }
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
function __phorj_fs_copy($from, $to) {
    $f = __phorj_path($from);
    $t = __phorj_path($to);
    // `std::fs::copy` opens the source first, so a missing source answers before a NUL target.
    if ($e = __phorj_fs_nul('FileSystemIoError', 'copy', $from)) { return $e; }
    if (!file_exists($f)) { return __phorj_fs_err('NotFound', 'copy', $from); }
    if ($e = __phorj_fs_nul('FileSystemIoError', 'copy', $from, $to)) { return $e; }
    if (is_dir($f)) { return __phorj_fs_err('IsADirectory', 'copy', $from); }
    // The native legs' order (`std::fs::copy`): open the target with no group or other access, set the
    // source's mode, THEN write, so a private file is never readable through its copy. PHP's `copy`
    // keeps no mode, and a `chmod` after it leaves the bytes readable in between.
    if (__phorj_fs_copy_bytes($f, $t) === false) { return __phorj_fs_err('FileSystemIoError', 'copy', $from); }
    return [true, null];
}
function __phorj_fs_move($from, $to) {
    $f = __phorj_path($from);
    $t = __phorj_path($to);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'move', $from, $to)) { return $e; }
    if (!file_exists($f)) { return __phorj_fs_err('NotFound', 'move', $from); }
    if (@rename($f, $t) === false) { return __phorj_fs_err('FileSystemIoError', 'move', $from); }
    return [true, null];
}
function __phorj_fs_delete($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'delete', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'delete', $path); }
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'delete', $path); }
    if (!is_writable(dirname($p))) { return __phorj_fs_err('PermissionDenied', 'delete', $path); }
    if (@unlink($p) === false) { return __phorj_fs_err('FileSystemIoError', 'delete', $path); }
    return [true, null];
}
function __phorj_fs_size($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'size', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'size', $path); }
    $s = @filesize($p);
    if ($s === false) { return __phorj_fs_err('FileSystemIoError', 'size', $path); }
    return [true, $s];
}
// `mkdir`: null when it is made, else why not, as the native legs name it, from the system's own words.
function __phorj_fs_mkdir($d, $mode = 0777) {
    // A thread-safe PHP follows a dead link itself and would make what it names.
    if (PHP_ZTS && is_link($d) && !file_exists($d)) { return 'AlreadyExists'; }
    if (PHP_ZTS && __phorj_fs_loops(dirname($d))) { return 'FileSystemIoError'; }
    error_clear_last();
    return @mkdir($d, $mode) ? null : [
        'File exists' => 'AlreadyExists', 'No such file or directory' => 'NotFound',
        'Not a directory' => 'NotADirectory', 'Permission denied' => 'PermissionDenied',
        'Operation not permitted' => 'PermissionDenied', 'No space left on device' => 'NoSpace',
    ][substr(error_get_last()['message'] ?? '', 9)] ?? 'FileSystemIoError';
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
function __phorj_fs_create_dir($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'createDir', $path)) { return $e; }
    if (strlen($p) >= PHP_MAXPATHLEN) { return __phorj_fs_err('FileSystemIoError', 'createDir', $path); }
    if ($p === '') { return [false, '<<FileSystemIoError>>Core.FileSystemModule.createDir: ``: the path is empty']; }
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
        elseif (!is_link($d) && !is_dir($up) && $up !== $d && ($why === 'NotFound' || !is_link($up))) {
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
function __phorj_fs_remove_dir($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'removeDir', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'removeDir', $path); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'removeDir', $path); }
    if (count(scandir($p)) > 2) { return __phorj_fs_err('DirNotEmpty', 'removeDir', $path); }
    if (@rmdir($p) === false) { return __phorj_fs_err('FileSystemIoError', 'removeDir', $path); }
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
function __phorj_fs_remove_dir_all($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'removeDirAll', $path)) { return $e; }
    if ($p === '/' || $p === '.' || $p === '..' || $p === '') {
        return __phorj_fs_err('PermissionDenied', 'removeDirAll', $path);
    }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'removeDirAll', $path); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'removeDirAll', $path); }
    if (!__phorj_fs_rmrf($p)) { return __phorj_fs_err('FileSystemIoError', 'removeDirAll', $path); }
    return [true, null];
}
function __phorj_fs_list_dir($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'listDir', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'listDir', $path); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'listDir', $path); }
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
function __phorj_fs_walk($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'walk', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err('NotFound', 'walk', $path); }
    if (!is_dir($p)) { return __phorj_fs_err('NotADirectory', 'walk', $path); }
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
function __phorj_fs_lock_open($path, $op) {
    $p = __phorj_path($path);
    $h = @fopen($p, 'c+');
    if ($h === false) {
        if (file_exists($p) && !is_readable($p)) { return [false, __phorj_fs_err('PermissionDenied', $op, $path)[1]]; }
        if (is_dir($p)) { return [false, __phorj_fs_err('IsADirectory', $op, $path)[1]]; }
        return [false, __phorj_fs_err('FileSystemIoError', $op, $path)[1]];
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
