//! DEC-658 — `Process.which(name): string?`: the absolute path a PATH lookup finds for `name`, or
//! `null`. It starts no process.
//!
//! The rules, the same on the PHP leg (`__phorj_proc_which`, `src/transpile/process_php.rs`):
//! - an empty name, or one holding `/` or NUL, is not a command name and gives `null` (DEC-681
//!   (1a); off unix a name holding `\` or a drive prefix such as `C:tool` is still looked up,
//!   PENDING as DEC-741);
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
//! Off unix (DEC-681 (2a), ruled 2026-12-12): in each entry the exact name is tried first, then the
//! name followed by each `PATHEXT` entry in its listed order, appended as written (so `cmd` comes
//! back as `…/cmd.EXE` when `PATHEXT` spells it so), before the next entry is tried; any regular
//! file counts. `PATHEXT` is split on `;` and its empty entries dropped; when it is unset, empty or
//! not UTF-8 only the exact name is tried (DEC-741, PENDING). On unix the list is always empty.

use crate::value::Value;
use std::ffi::OsStr;

pub(super) fn n_which(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(name)] => {
            let path = std::env::var_os("PATH");
            // Read off unix only: on unix the extension list is empty whatever the environment.
            let pathext = if cfg!(unix) {
                None
            } else {
                std::env::var_os("PATHEXT")
            };
            Ok(match which_in(name, path.as_deref(), pathext.as_deref()) {
                Some(p) => Value::Str(p.into()),
                None => Value::Null,
            })
        }
        _ => Err("Process.which expects (string)".into()),
    }
}

/// The lookup against an explicit PATH and PATHEXT (`None` = unset), so tests need no env mutation.
pub(super) fn which_in(
    name: &str,
    path: Option<&OsStr>,
    pathext: Option<&OsStr>,
) -> Option<String> {
    lookup(name, path, &exts_of(pathext), runnable)
}

/// `PATHEXT` as the list of suffixes to try: split on `;`, empty entries dropped, the rest kept as
/// written. Unset or not UTF-8 gives none (DEC-741, PENDING).
pub(super) fn exts_of(pathext: Option<&OsStr>) -> Vec<String> {
    pathext
        .and_then(OsStr::to_str)
        .map(|v| {
            v.split(';')
                .filter(|e| !e.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The lookup core, the same on every platform: per absolute UTF-8 entry, the exact name, then the
/// name followed by each of `exts`; the first candidate `runnable` accepts wins.
pub(super) fn lookup(
    name: &str,
    path: Option<&OsStr>,
    exts: &[String],
    runnable: impl Fn(&str) -> bool,
) -> Option<String> {
    if name.is_empty() || name.contains('/') || name.contains('\0') {
        return None;
    }
    std::env::split_paths(path?)
        .filter_map(|dir| dir.to_str().map(str::to_owned))
        .filter(|dir| std::path::Path::new(dir).is_absolute())
        .find_map(|dir| {
            let base = format!("{}/{name}", dir.trim_end_matches('/'));
            std::iter::once(base.clone())
                .chain(exts.iter().map(|e| format!("{base}{e}")))
                .find(|cand| runnable(cand))
        })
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
