//! PHP transpiler — the `__phorj_proc_run` helper (DEC-472), gated by `uses_proc_run`, and
//! `__phorj_proc_which` (DEC-658), gated by `uses_proc_which`.
//!
//! **`proc_open` is called with an ARRAY, never a string.** That is the whole point: the array form
//! (PHP 7.4+) passes argv to the OS directly with no shell, so `Process.run("echo", ["a ; rm -rf /"])`
//! passes one literal argument on this leg exactly as it does natively. Passing a string here would
//! reintroduce the injection surface DEC-472 exists to remove, on the leg least likely to be tested.
//!
//! It takes the `ProcessOptions` object itself (`null` for the plain `run`) and reads its fields, so
//! the options expression is evaluated once, as it is natively. The plain `run`'s default cap is
//! filled in at emission from `native::DEFAULT_MAX_OUTPUT` (64 MiB, DEC-654), so the legs share one
//! number.
//!
//! Captured bytes that are not UTF-8 become U+FFFD, one per maximal broken sequence, as Rust's
//! `String::from_utf8_lossy` does natively (`__phorj_utf8_scrub`); a `string` is always UTF-8.
//!
//! The helper returns the fields of the native's `ProcessOutcome` as a list (DEC-758) and the CALL SITE
//! constructs it via argument unpacking; the plain `run` passes the list through `__phorj_proc_result`,
//! which throws a fault where `runWith` throws a typed error, and builds a `ProcessResult`. That is the DEC-313 `FileSystemResult` precedent, and it is not cosmetic: a
//! `new ProcessResult(...)` written inside a global helper would bind whatever `ProcessResult` is
//! visible THERE, which in a namespaced program is the wrong class or none.
//!
//! Each stream is read up to `$maxOutput` bytes, then one more byte on its own (cutting a string at the
//! 64 MiB default would hold it twice, past PHP's own memory limit), and the child is killed past the cap
//! (DEC-654), so this leg is bounded like the native one and ends with the same text.
//!
//! Both pipes are drained while the child runs, never after the wait: a child that fills a pipe blocks
//! on write while we wait for it to exit — the same deadlock the native side spawns reader threads
//! to avoid. The child's input (DEC-759) is written in the same loop, without blocking, for the same
//! reason. `stream_select` wakes the loop when a pipe has bytes or takes some, or every 20 ms to look at
//! the clock. The call ends when both pipes have ended AND the child has, as natively.

use super::*;

impl Transpiler {
    pub(super) fn emit_proc_run_helper(&mut self) {
        if !self.gates.uses_proc_run {
            return;
        }
        let cap = crate::native::DEFAULT_MAX_OUTPUT.to_string();
        for line in PROC_RUN_HELPER.lines() {
            self.line(&line.replace("__DEFAULT_MAX_OUTPUT__", &cap));
        }
    }

    /// `Process.which` (DEC-658): the PATH walk, with the rules `native::registry_modules::
    /// process_run::which` documents. `clearstatcache()` first, so a `chmod` run between two calls
    /// is seen, as it is natively (Rust does not cache a stat). The candidate is built by string
    /// concatenation with the entry's trailing `/` trimmed, never canonicalised, the same bytes as
    /// the native leg. `is_executable` is NOT used: it asks the caller's access, the native leg can
    /// only read the mode bits (std has no `access(2)`), so both read the bits.
    pub(super) fn emit_proc_which_helper(&mut self) {
        if !self.gates.uses_proc_which {
            return;
        }
        for line in PROC_WHICH_HELPER.lines() {
            self.line(line);
        }
    }
}

const PROC_RUN_HELPER: &str = r#"function __phorj_proc_run($who, $program, $args, $o) {
$timeout = $o === null ? 0 : $o->timeout;
$cwd = $o === null ? null : $o->cwd;
$env = $o === null ? null : $o->env;
$maxOutput = $o === null ? __DEFAULT_MAX_OUTPUT__ : $o->maxOutput;
foreach (['timeout' => $timeout, 'maxOutput' => $maxOutput] as $name => $n) {
if ($n < 0) { throw new \Error("Process.runWith: `$name` must not be negative (0 means no limit)"); }
}
$cmd = array_merge([$program], $args);
$desc = [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => ['pipe', 'w']];
// What the native legs cannot start, and PHP throws at, takes or passes on in another form: no program,
// a variable without a name, a NUL byte in the program, an argument, the folder or the environment.
$bad = $program === '' || isset($env['']) || str_contains(implode('', $cmd) . ($cwd ?? '') . ($env === null ? '' : implode('', array_keys($env)) . implode('', $env)), "\0");
$envArg = null;
if ($env !== null && !$bad) { [$cmd, $envArg] = __phorj_proc_env($cmd, $cwd, $env + getenv(), isset($env['PATH'])); }
$proc = $cmd === null || $bad ? false : @proc_open($cmd, $desc, $pipes, $cwd, $envArg);
if ($proc === false) { return [1, $who . ": cannot start `" . $program . "`", '', '', -1]; }
$in = $o === null ? null : $o->stdin; $sent = 0;
if ($in === null || $in === '') { fclose($pipes[0]); $in = null; } else { stream_set_blocking($pipes[0], false); }
// The output waits in a temporary stream: a string that grows is copied, and two copies pass PHP's memory limit.
$store = @tmpfile() === false ? 'php://memory' : 'php://temp';
$got = [fopen($store, 'w+'), fopen($store, 'w+')]; $size = [0, 0]; $open = [$pipes[1], $pipes[2]]; $over = null; $start = microtime(true);
stream_set_blocking($open[0], false);
stream_set_blocking($open[1], false);
$read = function () use ($got, $who, &$size, &$open, &$over, $maxOutput) {
foreach ($open as $i => $p) {
$room = $maxOutput > 0 ? $maxOutput - $size[$i] : null;
if ($room !== 0) {
$n = @stream_copy_to_stream($p, $got[$i], $room);
if ($n === false) { throw new \Error($who . ": cannot store the output of the program"); }
$size[$i] += $n;
}
if ($size[$i] === $maxOutput && $maxOutput > 0 && (string)fread($p, 1) !== '') {
$over ??= $i;
unset($open[$i]);
} elseif (feof($p)) { unset($open[$i]); }
}
};
$kind = 0; $message = ''; $code = -1;
while (true) {
$st = proc_get_status($proc);
$read();
if ($over !== null) {
$kind = 3;
$message = $who . ": `" . $program . "` wrote more than " . $maxOutput . " bytes to " . ['stdout', 'stderr'][$over] . " and was killed (raise `maxOutput`, or set it to 0 for no limit)";
break;
}
if ($open === [] && !$st['running']) { $code = $st['exitcode']; break; }
if ($timeout > 0 && microtime(true) - $start >= $timeout) {
$kind = 2;
$message = $who . ": `" . $program . "` " . ($st['running'] ? "exceeded its " . $timeout . "s timeout and was killed" : "ended, but a process it started kept its output open past the " . $timeout . "s timeout");
break;
}
$r = $open; $w = $in === null ? [] : [$pipes[0]]; $e = null;
if (($r === [] && $w === []) || @stream_select($r, $w, $e, 0, 20000) === false) { usleep(20000); continue; }
if ($w !== []) {
// A failed write is a child that stopped reading: how it chose to read, not a failure of the call.
$n = @fwrite($pipes[0], substr($in, $sent, 65536));
$sent += (int)$n;
if ($n === false || $sent >= strlen($in)) { fclose($pipes[0]); $in = null; }
}
}
if ($in !== null) { fclose($pipes[0]); }
if ($kind !== 0) {
proc_terminate($proc, 9);
for ($n = 0; $n < 10 && $open !== []; $n++) { usleep(20000); $read(); }
}
fclose($pipes[1]); fclose($pipes[2]); proc_close($proc);
rewind($got[0]); rewind($got[1]);
// `env` could not start the program, whose own message names it: a file with an interpreter that is not there.
// The message starts with the path `env` was started by, or with `env` alone (coreutils 9.7).
if ($cmd[0] === '/usr/bin/env' && ($code === 126 || $code === 127) && $size[0] === 0) {
$why = (string)fgets($got[1]);
if (preg_match('~^(/usr/bin/)?env: ~', $why) === 1 && str_contains($why, $program)) { return [1, $who . ": cannot start `" . $program . "`", '', '', -1]; }
rewind($got[1]);
}
return [$kind, $message, __phorj_utf8_scrub(stream_get_contents($got[0])), __phorj_utf8_scrub(stream_get_contents($got[1])), $code];
}
function __phorj_proc_env($cmd, $cwd, $env, $ownPath) {
// PHP finds the program on its own PATH, not on the child's, leaves out a variable without a value, and
// takes a whole-number name for no name. `env` runs in the child and does all three. PHP's own environment
// stays as it is: other requests of a threaded server share it.
$set = [];
foreach ($env as $k => $v) { if (is_int($k) || $v === '') { $set[] = $k . '=' . $v; unset($env[$k]); } }
$named = str_contains($cmd[0], '/');
if (DIRECTORY_SEPARATOR !== '/' || ($set === [] && ($named || !$ownPath))) { return [$cmd, $env]; }
$path = in_array('PATH=', $set, true) ? '' : ($env['PATH'] ?? '/bin:/usr/bin');
$found = false;
clearstatcache();
foreach ($named ? [''] : explode(':', $path) as $dir) {
$at = $named ? $cmd[0] : ($dir === '' ? '.' : $dir) . '/' . $cmd[0];
if ($at[0] !== '/') { $at = ($cwd ?? '.') . '/' . $at; }
if (is_file($at) && is_executable($at)) { $found = true; break; }
}
if (!$found) { return [null, null]; }
// `env` reads a word with a `=` as a variable, so a shell starts a program of such a name.
if (str_contains($cmd[0], '=')) { array_unshift($cmd, '/bin/sh', '-c', 'exec "$0" "$@"'); }
return [array_merge(['/usr/bin/env', '--'], $set, $cmd), $env];
}
function __phorj_proc_result($o) {
if ($o[0] !== 0) { throw new \Error($o[1]); }
return array_slice($o, 2);
}"#;

const PROC_WHICH_HELPER: &str = r#"function __phorj_proc_which($name) {
if ($name === '' || strpos($name, '/') !== false || strpos($name, "\0") !== false) { return null; }
$path = getenv('PATH');
if ($path === false) { return null; }
$pe = DIRECTORY_SEPARATOR === '/' ? false : getenv('PATHEXT');
$exts = [];
if ($pe !== false && preg_match('//u', $pe) === 1) { foreach (explode(';', $pe) as $e) { if ($e !== '') { $exts[] = $e; } } }
clearstatcache();
foreach (explode(PATH_SEPARATOR, $path) as $dir) {
if (preg_match('//u', $dir) !== 1) { continue; }
if (DIRECTORY_SEPARATOR === '/' ? ($dir === '' || $dir[0] !== '/') : preg_match('~^([A-Za-z]:[\\\\/]|[\\\\/]{2})~', $dir) !== 1) { continue; }
$base = rtrim($dir, '/') . '/' . $name;
foreach (array_merge([''], $exts) as $e) {
$cand = $base . $e;
if (is_file($cand) && (DIRECTORY_SEPARATOR !== '/' || (fileperms($cand) & 0111) !== 0)) { return $cand; }
}
}
return null;
}"#;
