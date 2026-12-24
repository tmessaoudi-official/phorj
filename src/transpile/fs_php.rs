//! PHP transpiler — the `__phorj_fs_*` runtime helpers (DEC-313), gated by `uses_fs`.
//!
//! Each helper mirrors one `Core.Native.FileSystem` native (`src/native/fs.rs`) and returns a
//! 2-tuple `[ok, payload]`; the CALL SITE wraps it into the `FileSystemResult` enum (`new Ok(...)`
//! / `new Err(...)`) so the class references bind in the caller's namespace context (the DEC-313 R1
//! risk — a global helper's `new Ok` could bind the wrong class in a namespaced program).
//!
//! Error contract (DEC-313 ruling): the `<<Kind>>` marker IS the byte-identity contract. PHP gives no
//! error code, so a helper does the thing and reads the reason from the system's own words in the warning
//! PHP left (`__phorj_fs_why`), as the native legs' `classify` reads the code; a stat leaves none, so
//! `readlink` is asked instead (`__phorj_fs_gone`). What PHP would do otherwise than the system comes
//! before the call: it folds `a/..` and a last `/` away when it opens a file (`__phorj_fs_open`).
//! `__phorj_fs_run` clears the last error first, so a stale one never counts.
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
        for line in super::fs_dir_php::FS_DIR_HELPERS.lines() {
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
}
// Whether `$p` is a link whose text ends in `/`, so it can only lead to a folder. PHP would make the file
// the text names without that `/`.
function __phorj_fs_to_folder($p) {
    for ($n = 0; $n < 40 && is_link($p); $n++) {
        $l = readlink($p);
        $p = str_starts_with($l, '/') ? $l : dirname($p) . '/' . $l;
        if (str_ends_with($p, '/')) { return is_dir(dirname($p)); }
    }
    return false;
}
// Whether the system refuses `$p` where a thread-safe PHP would act on another file: it drops `a/..` and a
// last `/.` itself. `$ends` is the last names the call may not have. The system's words are left to read.
function __phorj_fs_refused($p, $ends = '') {
    if (!PHP_ZTS || DIRECTORY_SEPARATOR === '\\' || $p === '') { return false; }
    $end = $ends !== '' && preg_match('~(\A|/)(' . $ends . ')/*\z~', $p);
    if (!$end && !preg_match('~(\A|/)\.\.(/|\z)|/\./*\z~', $p)) { return false; }
    error_clear_last();
    @readlink($p);
    $m = error_get_last()['message'] ?? '';
    if ($end || ($m !== '' && !str_ends_with($m, 'Invalid argument'))) { return true; }
    error_clear_last();
    return false;
}
// Whether the system refuses to rename `$f` to `$t` where a thread-safe PHP would rename another name.
function __phorj_fs_fixed($f, $t) {
    return __phorj_fs_refused($f, '\.\.?') || __phorj_fs_refused(dirname($t))
        || (in_array(basename($t), ['.', '..'], true) && __phorj_fs_refused($t, '\.\.?'));
}
// Runs file calls on PHP's own error handling: an error handler of the application would take the text
// `__phorj_fs_why` reads, or throw for a warning the call silences. The system's words are asked in
// English, and the last stat, which PHP keeps, is dropped.
function __phorj_fs_run($calls, ...$args) {
    error_clear_last();
    clearstatcache();
    $words = defined('LC_MESSAGES') ? setlocale(LC_MESSAGES, '0') : false;
    if ($words) { setlocale(LC_MESSAGES, 'C'); }
    set_error_handler(fn() => false);
    try { return $calls(...$args); } finally {
        restore_error_handler();
        if ($words) { setlocale(LC_MESSAGES, $words); }
    }
}"#;

/// The helper bodies as literal PHP (no interpolation — simpler to keep in sync with `fs.rs`).
const FS_HELPERS: &str = r#"// The error of a verb on `$p`; without a kind, the last call that failed says which.
function __phorj_fs_err($kind, $op, $p) {
    $kind ??= $p === '' ? 'NotFound' : __phorj_fs_why();
    return [false, '<<' . $kind . '>>Core.FileSystemModule.' . $op . ': `' . $p . '`'];
}
// Why the last call failed, in the system's own words: PHP gives no code.
function __phorj_fs_why($else = 'FileSystemIoError') {
    $m = error_get_last()['message'] ?? '';
    foreach ([
        'No such file or directory' => 'NotFound', 'Permission denied' => 'PermissionDenied',
        'Operation not permitted' => 'PermissionDenied', 'File exists' => 'AlreadyExists',
        'Not a directory' => 'NotADirectory', 'Is a directory' => 'IsADirectory',
        'Directory not empty' => 'DirNotEmpty', 'No space left on device' => 'NoSpace',
    ] as $words => $kind) {
        if (str_ends_with($m, $words)) { return $kind; }
    }
    return $else;
}
// Why there is nothing at `$p`, which a stat does not say. The last `/` follows a link.
function __phorj_fs_gone($p, $last = '/') {
    if ($p === '') { return 'NotFound'; }
    error_clear_last();
    @readlink($p . $last);
    // On Windows a link's words are its own.
    return __phorj_fs_why(DIRECTORY_SEPARATOR === '\\' ? 'NotFound' : 'FileSystemIoError');
}
// Why a call on `$p` failed. To list a folder or to set a mode, a thread-safe PHP looks for `$p` first
// and calls whatever stops it a missing file.
function __phorj_fs_blocked($p) {
    $why = $p === '' ? 'NotFound' : __phorj_fs_why();
    return $why === 'NotFound' ? __phorj_fs_gone($p) : $why;
}
// `$p` opened, or why it cannot be. PHP folds `a/..` and a last `/` away before the system sees them, so
// what the system says of those comes first.
function __phorj_fs_open($p, $mode) {
    if ($mode === 'rb') {
        if (!file_exists($p)) { return __phorj_fs_gone($p); }
    } else {
        if (!is_dir(dirname($p))) { return __phorj_fs_gone(dirname($p)); }
        if (is_dir($p) || str_ends_with($p, '/')) { return 'IsADirectory'; }
        if (__phorj_fs_to_folder($p)) { return 'IsADirectory'; }
        // A link to nothing makes the file it names, unless the way there is blocked.
        if (is_link($p) && !file_exists($p) && ($why = __phorj_fs_gone($p)) !== 'NotFound') { return $why; }
        error_clear_last();
    }
    $h = @fopen($p, $mode);
    return $h === false ? __phorj_fs_why() : $h;
}
// A path holding a NUL byte: every PHP path builtin throws `ValueError` there, where the native legs'
// `std::fs` returns an `InvalidInput` error (`FileSystemIoError`). Each path helper runs this check
// where a NUL first matters natively (after a missing source or a missing folder, which a folder named
// with a NUL is), so the leg answers as the native ones do.
function __phorj_fs_nul($kind, $op, ...$ps) {
    foreach ($ps as $p) { if (str_contains($p, "\0")) { return __phorj_fs_err($kind, $op, $ps[0]); } }
    return null;
}
function __phorj_fs_read_bytes($path, $op = 'readBytes') {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', $op, $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err(__phorj_fs_gone($p), $op, $path); }
    $t = @file_get_contents($p);
    // A read that fails half way (a folder's does) leaves a warning and what was read.
    return $t === false || error_get_last() !== null ? __phorj_fs_err(null, $op, $path) : [true, $t];
}
function __phorj_fs_read_text($path) {
    $r = __phorj_fs_read_bytes($path, 'readText');
    if ($r[0] && !preg_match('//u', $r[1])) { return __phorj_fs_err('FileSystemIoError', 'readText', $path); }
    return $r;
}
// The streaming-lines twin. Ladder case 1: PHP has `fgets`, so the mapping is faithful and
// no `E-TRANSPILE-*` quarantine is needed. Mirrors `native::fs_lines` exactly, including the two
// properties the prelude depends on: the chunk KEEPS its terminators (so the caller's byte-offset
// advance is exact) and it never ends mid-line (so the caller never stitches).
function __phorj_fs_read_lines_chunk($path, $off) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'lines', $path)) { return $e; }
    if ($off < 0) { return [false, '<<FileSystemIoError>>Core.FileSystemModule.lines: `' . $path . '`: negative offset ' . $off]; }
    $h = __phorj_fs_open($p, 'rb');
    if (is_string($h)) { return __phorj_fs_err($h, 'lines', $path); }
    if (fseek($h, $off) !== 0) { fclose($h); return __phorj_fs_err('FileSystemIoError', 'lines', $path); }
    $buf = '';
    while (strlen($buf) < 65536) {
        $r = @fread($h, 65536 - strlen($buf));
        if ($r === false || $r === '') { break; }
        $buf .= $r;
    }
    // Stopped mid-line: `fgets` continues from the current position to the next newline (inclusive) or
    // EOF, which is precisely the Rust side's byte-at-a-time extension.
    if ($buf !== '' && substr($buf, -1) !== "\n") {
        $rest = @fgets($h);
        if ($rest !== false) { $buf .= $rest; }
    }
    fclose($h);
    if (error_get_last() !== null) { return __phorj_fs_err(null, 'lines', $path); }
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
    if (is_dir($p)) { return __phorj_fs_err('IsADirectory', 'forEachLine', $path); }
    // Only the open runs under `__phorj_fs_run`: the closure keeps the application's error handler.
    $h = __phorj_fs_run('__phorj_fs_open', $p, 'rb');
    if (is_string($h)) { return __phorj_fs_err($h, 'forEachLine', $path); }
    while (($l = @fgets($h)) !== false) {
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
    $whole = feof($h);
    fclose($h);
    return $whole ? [true, null] : __phorj_fs_err('FileSystemIoError', 'forEachLine', $path);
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
function __phorj_fs_put($path, $c, $append, $op) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', $op, $path)) { return $e; }
    $h = __phorj_fs_open($p, $append ? 'ab' : 'wb');
    if (is_string($h)) { return __phorj_fs_err($h, $op, $path); }
    $ok = __phorj_fs_write_all($h, $c);
    fclose($h);
    return $ok ? [true, null] : __phorj_fs_err(null, $op, $path);
}
// `$p` without the `/` and the `/.` at its end, which are no part of a name, as natively.
function __phorj_fs_named($p) {
    return preg_replace('~(?<=[^/])(?:/+\.)*/*$~D', '', $p);
}
// The rest of `$in` written to `$out`. `stream_copy_to_stream` fails without saying why.
function __phorj_fs_pump($in, $out) {
    while (!feof($in)) {
        $part = @fread($in, 1 << 18);
        if ($part === false || ($part !== '' && !__phorj_fs_write_all($out, $part))) { return false; }
    }
    return error_get_last() === null;
}
// The native legs' order: open the source, open the target with no group or other access, set the
// source's mode, THEN write, so a private file is never readable through its copy. PHP's `copy` keeps no
// mode, and a `chmod` after it leaves the bytes readable in between.
function __phorj_fs_copy($from, $to) {
    $f = __phorj_path($from);
    $t = __phorj_path($to);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'copy', $from)) { return $e; }
    $in = __phorj_fs_open($f, 'rb');
    if (is_string($in)) { return __phorj_fs_err($in, 'copy', $from); }
    if (!is_file($f)) { return __phorj_fs_err('FileSystemIoError', 'copy', $from); }
    if ($e = __phorj_fs_nul('FileSystemIoError', 'copy', $from, $to)) { return $e; }
    // One file under two names: opening it to write would empty it.
    if (is_file($t) && ($s = fstat($in)) && ($o = stat($t)) && $s['ino'] === $o['ino'] && $s['dev'] === $o['dev']) {
        return [true, null];
    }
    $old = umask(0077); $out = __phorj_fs_open($t, 'wb'); umask($old);
    if (is_string($out)) { return __phorj_fs_err($out, 'copy', $from); }
    // Only a regular target takes the mode, as natively (`std::fs::copy` leaves `/dev/null` alone).
    clearstatcache(true, $t);
    $ok = (DIRECTORY_SEPARATOR === '\\' || !is_file($t) || @chmod($t, fileperms($f) & 07777))
        && __phorj_fs_pump($in, $out);
    fclose($in);
    fclose($out);
    return $ok ? [true, null] : __phorj_fs_err(null, 'copy', $from);
}
function __phorj_fs_move($from, $to) {
    $f = __phorj_path($from);
    $t = __phorj_path($to);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'move', $from, $to)) { return $e; }
    // To another disk, PHP copies the file; the system refuses.
    $a = @stat(dirname($f)); $b = @stat(dirname($t));
    if ($a && $b && $a['dev'] !== $b['dev']) { return __phorj_fs_err('FileSystemIoError', 'move', $from); }
    if ($t === '') { return __phorj_fs_err('NotFound', 'move', $from); }
    return !__phorj_fs_fixed($f, $t) && @rename($f, $t) ? [true, null] : __phorj_fs_err(null, 'move', $from);
}
function __phorj_fs_delete($path) {
    if ($e = __phorj_fs_nul('FileSystemIoError', 'delete', $path)) { return $e; }
    $p = __phorj_path($path);
    return !__phorj_fs_refused($p) && @unlink($p) ? [true, null] : __phorj_fs_err(null, 'delete', $path);
}
function __phorj_fs_size($path) {
    $p = __phorj_path($path);
    if ($e = __phorj_fs_nul('FileSystemIoError', 'size', $path)) { return $e; }
    if (!file_exists($p)) { return __phorj_fs_err(__phorj_fs_gone($p), 'size', $path); }
    $s = @filesize($p);
    return $s === false ? __phorj_fs_err('FileSystemIoError', 'size', $path) : [true, $s];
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
    $h = __phorj_fs_open(__phorj_path($path), 'c+');
    return is_string($h) ? __phorj_fs_err($h, $op, $path) : [true, $h];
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
