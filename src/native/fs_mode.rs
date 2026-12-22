//! `Core.FileSystemModule` — permission bits (DEC-763): `setMode(path, mode)`, and the `mode` a folder or
//! file is CREATED with (`createDir`, `createNew`, `createNewBytes`).
//!
//! The contract both legs keep (the PHP twins are in `src/transpile/fs_mode_php.rs`):
//! - the bits are exactly those asked, whatever the process umask: created with no more than them, then
//!   set, so an entry never exists with wider bits;
//! - `createDir(p, mode)` gives them to every folder it creates. A folder already at `p` is kept as it is
//!   when its bits are within `mode`, and refused (`AlreadyExists`) when they are wider: a call that
//!   returns means the folder is no more open than asked;
//! - `setMode` follows a link, as `chmod` does; a missing path is `NotFound`;
//! - `mode` is 0 to 0o7777; anything else is an error naming it.
//!
//! On Windows only the read-only flag exists, as for PHP's `chmod` there: `setMode` sets it from the
//! owner's write bit and a mode given at creation changes nothing.

use super::fs_bodies::{classify, wrap};
use super::fs_durable::marker;
use crate::value::Value;
use std::path::Path;

/// The bits of a `mode` argument, or the error naming a value that is not one.
pub(super) fn checked(op: &str, path: &str, mode: i64) -> Result<u32, String> {
    u32::try_from(mode)
        .ok()
        .filter(|m| *m <= 0o7777)
        .ok_or_else(|| {
            marker(
                "FileSystemIoError",
                op,
                path,
                &format!("mode {mode} is not between 0 and 0o7777"),
            )
        })
}

pub(super) fn permissions(mode: u32) -> Option<std::fs::Permissions> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = mode;
        None
    }
}

pub(super) fn fs_set_mode(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Str(p), Value::Int(mode)] = args else {
        return Err("Core.FileSystemModule.__setMode expects (string path, int mode)".into());
    };
    Ok(wrap(checked("setMode", p, *mode).and_then(|m| set(p, m))))
}

fn set(p: &str, mode: u32) -> Result<Value, String> {
    const OP: &str = "setMode";
    if !Path::new(p).exists() {
        return Err(marker("NotFound", OP, p, "nothing is at this path"));
    }
    let perms = match permissions(mode) {
        Some(perms) => perms,
        None => {
            let meta = std::fs::metadata(p).map_err(|e| classify(OP, p, &e))?;
            let mut perms = meta.permissions();
            perms.set_readonly(mode & 0o200 == 0);
            perms
        }
    };
    std::fs::set_permissions(p, perms)
        .map(|()| Value::Null)
        .map_err(|e| classify(OP, p, &e))
}

/// `createDir(path, mode)`.
pub(super) fn fs_create_dir_mode(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Str(p), Value::Int(mode)] = args else {
        return Err("Core.FileSystemModule.__createDirMode expects (string path, int mode)".into());
    };
    Ok(wrap(
        checked("createDir", p, *mode).and_then(|m| create_dir(p, m)),
    ))
}

/// An empty path names no folder to make.
pub(super) fn named(op: &str, p: &str) -> Result<(), String> {
    if p.is_empty() {
        return Err(marker("FileSystemIoError", op, p, "the path is empty"));
    }
    Ok(())
}

fn create_dir(p: &str, mode: u32) -> Result<Value, String> {
    const OP: &str = "createDir";
    named(OP, p)?;
    if Path::new(p).is_dir() {
        return keep(p, mode);
    }
    // The folders to create, the deepest first. `a/.` is `a`.
    let whole: std::path::PathBuf = Path::new(p).components().collect();
    let mut missing = Vec::new();
    for dir in whole.ancestors() {
        if dir.as_os_str().is_empty() || dir.is_dir() {
            break;
        }
        if dir.exists() {
            let kind = if missing.is_empty() {
                "AlreadyExists"
            } else {
                "NotADirectory"
            };
            return Err(marker(kind, OP, p, "a file is in the way"));
        }
        missing.push(dir);
    }
    // Nothing left to make: another process made the folder since the first look.
    let mut made = false;
    for dir in missing.iter().rev() {
        made = make(dir, mode).map_err(|e| classify(OP, p, &e))?;
    }
    // A folder another process made has its bits, not ours.
    if made {
        Ok(Value::Null)
    } else {
        keep(p, mode)
    }
}

/// The answer for a folder that is there already: kept when it is no wider than `mode`.
fn keep(p: &str, mode: u32) -> Result<Value, String> {
    const OP: &str = "createDir";
    match wider_than(p, mode).map_err(|e| classify(OP, p, &e))? {
        Some(has) => Err(marker(
            "AlreadyExists",
            OP,
            p,
            &format!(
                "the folder is there with wider permissions (0o{has:o}) than asked (0o{mode:o})"
            ),
        )),
        None => Ok(Value::Null),
    }
}

/// The bits a folder has beyond `mode`'s, as its whole mode; `None` where it has none (or no bits exist).
fn wider_than(p: &str, mode: u32) -> std::io::Result<Option<u32>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let has = std::fs::metadata(p)?.permissions().mode() & 0o7777;
        // Only access bits open a folder; set-id and sticky do not.
        Ok((has & 0o777 & !mode != 0).then_some(has))
    }
    #[cfg(not(unix))]
    {
        let _ = (p, mode);
        Ok(None)
    }
}

/// Whether the folder was made; `false` when one is there already.
fn make(dir: &Path, mode: u32) -> std::io::Result<bool> {
    #[cfg(unix)]
    let b = {
        use std::os::unix::fs::DirBuilderExt;
        let mut b = std::fs::DirBuilder::new();
        b.mode(mode);
        b
    };
    #[cfg(not(unix))]
    let b = std::fs::DirBuilder::new();
    // `a/..` names a folder that exists once `a` does.
    match b.create(dir) {
        Err(e) if !(e.kind() == std::io::ErrorKind::AlreadyExists && dir.is_dir()) => {
            return Err(e)
        }
        Err(_) => return Ok(false),
        Ok(()) => {}
    }
    // The umask may have taken bits away.
    if let Some(perms) = permissions(mode) {
        std::fs::set_permissions(dir, perms)?;
    }
    Ok(true)
}

#[cfg(all(test, unix))]
#[path = "fs_mode_tests.rs"]
mod tests;
