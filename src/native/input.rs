//! `Core.Native.Input` — the stdin natives behind the `Core.Input` prelude (DEC-281).
//!
//! The read side of the process boundary, `Core.Output`'s twin: piped/redirected data
//! (`cat file | phg run s.phg`, `phg run s.phg < file`) becomes readable. All four natives are
//! `pure: false` (their results depend on the process's stdin, not the program text), so any
//! program touching them is quarantined from the byte-identity differential exactly like
//! `Core.Process` — validated instead by `tests/stdin.rs` on both backends under the override
//! seam below. The PHP legs are REAL (`php://stdin` via the CLI `STDIN` constant), so `Core.Input`
//! programs transpile — unlike the `Core.Native.Session`/DB ladder modules.
//!
//! Two process-global controls (same `RwLock` pattern as `process::PROCESS_ARGS`):
//! - **Override seam** — tests inject a stdin buffer (with a read cursor, since `readLine`
//!   consumes progressively); `phg test`-style embedding stays deterministic.
//! - **Disable flag** — `phg serve` disables stdin before workers run: web input is the
//!   `Request`, and a worker blocking on the terminal's stdin would hang the server. Disabled
//!   reads behave as an already-exhausted pipe (empty / EOF), never an error.
//!
//! Line semantics: `readLine` strips the trailing `\n`/`\r\n` (the PHP leg `rtrim`s identically —
//! byte-identity is preserved by construction, not by matching `fgets`'s keep-the-newline shape)
//! and returns `null` at EOF. Both text reads are lossy UTF-8 reads (each invalid sequence → U+FFFD, on
//! the PHP leg through `__phorj_utf8_scrub`, DEC-788); `readAllBytes` is the exact-bytes escape hatch.
//!
//! A read that waits when the process is signalled ends as at end of input (DEC-798, `input_wait`),
//! once the program has the shutdown handler in. PHP reads no signal (`pcntl` is an ini extension), so
//! its leg keeps waiting: the disclosed difference `Time.sleep` has.

use super::*;
use crate::types::Ty;
use crate::value::{alloc, Value};
use std::rc::Rc;
use std::sync::RwLock;

/// Test-injected stdin: the buffer plus a cursor (`readLine` consumes progressively).
struct StdinOverride {
    buf: Vec<u8>,
    pos: usize,
}

static STDIN_OVERRIDE: RwLock<Option<StdinOverride>> = RwLock::new(None);

/// True once `phg serve` disabled stdin (workers must never block on the terminal).
static STDIN_DISABLED: RwLock<bool> = RwLock::new(false);

/// Inject (or clear) the stdin the natives read — the `tests/stdin.rs` seam. Resets the cursor.
pub fn set_stdin_override(bytes: Option<Vec<u8>>) {
    if let Ok(mut g) = STDIN_OVERRIDE.write() {
        *g = bytes.map(|buf| StdinOverride { buf, pos: 0 });
    }
}

/// Disable stdin for the rest of the process (`phg serve`): reads behave as an exhausted pipe.
pub fn set_stdin_disabled() {
    if let Ok(mut g) = STDIN_DISABLED.write() {
        *g = true;
    }
}

fn disabled() -> bool {
    STDIN_DISABLED.read().map(|g| *g).unwrap_or(false)
}

/// Read-only view of the flag above, for tests that assert the `phg serve` preamble sets it (S3.4's
/// guard ordering depends on that being true, and on there being no inverse).
#[cfg(test)]
#[must_use]
pub(crate) fn stdin_disabled() -> bool {
    disabled()
}

/// Drain the remaining override bytes, or `None` when no override is active.
fn override_read_all() -> Option<Vec<u8>> {
    let mut g = STDIN_OVERRIDE.write().ok()?;
    let o = g.as_mut()?;
    let rest = o.buf[o.pos..].to_vec();
    o.pos = o.buf.len();
    Some(rest)
}

/// One override line (cursor to the next `\n`, exclusive), or `Some(None)` at override-EOF, or
/// `None` when no override is active.
#[allow(clippy::option_option)]
fn override_read_line() -> Option<Option<Vec<u8>>> {
    let mut g = STDIN_OVERRIDE.write().ok()?;
    let o = g.as_mut()?;
    if o.pos >= o.buf.len() {
        return Some(None);
    }
    let rest = &o.buf[o.pos..];
    let end = rest
        .iter()
        .position(|&b| b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(rest.len());
    let line = rest[..end].to_vec();
    o.pos += end;
    Some(Some(line))
}

/// Strip one trailing `\n` or `\r\n` (the PHP leg's `rtrim($l, "\r\n")` on a single `fgets` line —
/// which carries at most one terminator — is byte-identical).
fn strip_eol(mut line: Vec<u8>) -> Vec<u8> {
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    }
    line
}

fn read_all_bytes() -> Result<Vec<u8>, String> {
    if disabled() {
        return Ok(Vec::new());
    }
    if let Some(rest) = override_read_all() {
        return Ok(rest);
    }
    super::input_wait::read_to_end()
}

/// `bytes` as a text, U+FFFD in place of what is not UTF-8.
fn lossy(bytes: Vec<u8>) -> Result<Value, String> {
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => {
            alloc::admit::<[u8; 6]>(e.as_bytes().len())?; // three for a byte, in a buffer that doubled
            String::from_utf8_lossy(e.as_bytes()).into_owned()
        }
    };
    Ok(Value::Str(text.into()))
}

fn input_read_all(_args: &[Value], _: &mut String) -> Result<Value, String> {
    lossy(read_all_bytes()?)
}

fn input_read_all_bytes(_args: &[Value], _: &mut String) -> Result<Value, String> {
    Ok(Value::Bytes(Rc::new(read_all_bytes()?)))
}

fn input_read_line(_args: &[Value], _: &mut String) -> Result<Value, String> {
    if disabled() {
        return Ok(Value::Null);
    }
    let raw = if let Some(over) = override_read_line() {
        over
    } else {
        super::input_wait::read_line()?
    };
    match raw {
        None => Ok(Value::Null),
        Some(bytes) => lossy(strip_eol(bytes)),
    }
}

fn input_is_interactive(_args: &[Value], _: &mut String) -> Result<Value, String> {
    if disabled() || STDIN_OVERRIDE.read().map(|g| g.is_some()).unwrap_or(false) {
        return Ok(Value::Bool(false));
    }
    use std::io::IsTerminal;
    Ok(Value::Bool(std::io::stdin().is_terminal()))
}

pub(crate) fn input_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.Native.Input",
            name: "readAll",
            params: vec![],
            ret: Ty::String,
            pure: false,
            eval: NativeEval::Pure(input_read_all),
            // CLI SAPI defines STDIN; a non-CLI context (no stdin) reads as empty.
            lift_from: &[],
            php: |_| {
                "(defined('STDIN') ? (($__phorj_in = stream_get_contents(STDIN)) === false ? '' : __phorj_utf8_scrub($__phorj_in)) : '')"
                    .to_string()
            },
        },
        NativeFn {
            module: "Core.Native.Input",
            name: "readAllBytes",
            params: vec![],
            ret: Ty::Bytes,
            pure: false,
            eval: NativeEval::Pure(input_read_all_bytes),
            // Phorj `bytes` rides a PHP string — the same raw read serves both.
            lift_from: &[],
            php: |_| {
                "(defined('STDIN') ? (($__phorj_in = stream_get_contents(STDIN)) === false ? '' : $__phorj_in) : '')"
                    .to_string()
            },
        },
        NativeFn {
            module: "Core.Native.Input",
            name: "readLine",
            params: vec![],
            ret: Ty::Optional(Box::new(Ty::String)),
            pure: false,
            eval: NativeEval::Pure(input_read_line),
            // EXACTLY one terminator strips (`\n` or `\r\n`) — NOT `rtrim($l, "\r\n")`, which would
            // eat every trailing CR (a line body ending in bare `\r` must survive, matching the
            // Rust strip_eol; PCRE is Tier-1).
            lift_from: &[],
            php: |_| {
                "(defined('STDIN') ? (($__phorj_l = fgets(STDIN)) === false ? null : __phorj_utf8_scrub(preg_replace(\"/\\r?\\n$/\", '', $__phorj_l))) : null)"
                    .to_string()
            },
        },
        NativeFn {
            module: "Core.Native.Input",
            name: "isInteractive",
            params: vec![],
            ret: Ty::Bool,
            pure: false,
            eval: NativeEval::Pure(input_is_interactive),
            lift_from: &[],
            php: |_| {
                "(defined('STDIN') && function_exists('stream_isatty') ? stream_isatty(STDIN) : false)"
                    .to_string()
            },
        },
    ]
}
