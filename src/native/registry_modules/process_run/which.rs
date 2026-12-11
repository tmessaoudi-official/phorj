//! DEC-658 — `Process.which(name): string?`: the absolute path a PATH lookup finds for `name`, or
//! `null`. It starts no process.
//!
//! The rules, the same on the PHP leg (`__phorj_proc_which`, `src/transpile/process_php.rs`):
//! - an empty name, or one holding `/` or NUL, is not a command name and gives `null` (a
//!   path-shaped name is PENDING as DEC-681);
//! - PATH entries are tried in order; an entry that is not absolute (the empty entry and `.` mean
//!   the working directory to a shell) is skipped, because the ruling promises an absolute path;
//! - the candidate is the entry with its trailing `/` trimmed, then `/`, then the name, as a string
//!   (never canonicalised, so a symlink is returned as found);
//! - it is accepted when it is a regular file after following symlinks and has an execute bit for
//!   anyone (`mode & 0o111`). That is the mode bits, not the caller's access: std has no `access(2)`
//!   and PHP's `is_executable` asks the caller's access, so both legs read the bits. A file whose
//!   only execute bit belongs to another user is returned, and `Process.run` then fails on it;
//! - an entry that is not UTF-8 is skipped (a phorj `string` cannot hold it).
//!
//! Off unix (DEC-681, PENDING): the exact name only, `PATHEXT` is not tried, and any regular file
//! counts.

use crate::value::Value;
use std::ffi::OsStr;

pub(super) fn n_which(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(name)] => Ok(match which_in(name, std::env::var_os("PATH").as_deref()) {
            Some(p) => Value::Str(p.into()),
            None => Value::Null,
        }),
        _ => Err("Process.which expects (string)".into()),
    }
}

/// The lookup against an explicit PATH value (`None` = PATH unset), so tests need no env mutation.
pub(super) fn which_in(name: &str, path: Option<&OsStr>) -> Option<String> {
    if name.is_empty() || name.contains('/') || name.contains('\0') {
        return None;
    }
    std::env::split_paths(path?)
        .filter_map(|dir| dir.to_str().map(str::to_owned))
        .filter(|dir| std::path::Path::new(dir).is_absolute())
        .map(|dir| format!("{}/{name}", dir.trim_end_matches('/')))
        .find(|cand| runnable(cand))
}

#[cfg(unix)]
fn runnable(cand: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(cand).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(cand: &str) -> bool {
    std::fs::metadata(cand).is_ok_and(|m| m.is_file())
}

#[cfg(test)]
#[path = "which_tests.rs"]
mod tests;
