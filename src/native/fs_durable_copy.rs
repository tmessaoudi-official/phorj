//! `FileSystem.copyAtomic(from, to)` and `FileSystem.copyNew(from, to)` (R3b, DEC-720): durable copies
//! that keep the SOURCE's mode, for a private file whose copies must stay private (expertise-lab's
//! `_place`: the config copied to `.orig`, never overwritten, and to `.bak`, replaced).
//!
//! Both read the source through one open handle (its mode comes from that handle, not a second path
//! lookup), fill a temp file in the target's folder that is created private and given the source's
//! mode BEFORE its first byte (`temp_with`), fsync it, rename it into place and fsync the folder:
//! - **`copyAtomic`** replaces the target whole or changes nothing; the copy takes the SOURCE's mode,
//!   not the replaced file's (the difference from `writeAtomic`, DEC-715).
//! - **`copyNew`** never overwrites: like `createNew` (DEC-711), the name is reserved with O_EXCL as an
//!   empty file first, so an existing entry, a dangling link included, is `AlreadyExists`.
//!
//! The checks run in one order on every leg (the PHP twin in `src/transpile/fs_durable_php.rs`): the
//! source (missing: `NotFound`; a folder: `IsADirectory`; not a regular file: `FileSystemIoError`), then
//! the target's folder (`NotFound`), then a folder at the target (`IsADirectory`). On Windows the mode is
//! not copied, as `writeAtomic` keeps none there.

use super::fs_bodies::classify;
use super::fs_durable::{check_folder, marker, remove_quietly, temp_with};
use crate::value::Value;
use std::fs::{File, OpenOptions};
use std::path::Path;

type Io<T> = std::io::Result<T>;

/// The source, opened once, with the mode its copy must end with (`None` on Windows).
fn open_source(op: &str, from: &str) -> Result<(File, Option<std::fs::Permissions>), String> {
    // Where the platform refuses to open a folder at all, the folder is still the reason.
    let src = File::open(from).map_err(|e| match Path::new(from).is_dir() {
        true => marker("IsADirectory", op, from, "a folder is at this path"),
        false => classify(op, from, &e),
    })?;
    let meta = src.metadata().map_err(|e| classify(op, from, &e))?;
    if meta.is_dir() {
        return Err(marker("IsADirectory", op, from, "a folder is at this path"));
    }
    if !meta.is_file() {
        return Err(marker("FileSystemIoError", op, from, "not a regular file"));
    }
    Ok((src, cfg!(unix).then(|| meta.permissions())))
}

pub(super) fn copy_durable_with(
    op: &str,
    from: &str,
    to: &str,
    replace: bool,
    sync: &dyn Fn(&Path) -> Io<()>,
) -> Result<Value, String> {
    let (mut src, mode) = open_source(op, from)?;
    let dir = check_folder(op, to)?;
    if Path::new(to).is_dir() {
        return Err(marker("IsADirectory", op, to, "a folder is at this path"));
    }
    if !replace {
        // The reservation (empty, so nothing readable): O_EXCL refuses any existing entry, a dangling
        // symlink included.
        let reserved = OpenOptions::new().write(true).create_new(true).open(to);
        drop(reserved.map_err(|e| classify(op, to, &e))?);
    }
    let abandon = |e: String| {
        if !replace {
            remove_quietly(Path::new(to));
        }
        e
    };
    let tmp = temp_with(&dir, op, to, mode, &mut |f| {
        std::io::copy(&mut src, f).map(|_| ())
    })
    .map_err(abandon)?;
    if let Err(e) = std::fs::rename(&tmp, to) {
        remove_quietly(&tmp);
        return Err(abandon(classify(op, to, &e)));
    }
    let done = if replace { "replaced" } else { "created" };
    sync(&dir).map_err(|e| {
        marker(
            "NotSynced",
            op,
            to,
            &format!("{done}, but its folder fsync failed: {e}"),
        )
    })?;
    Ok(Value::Null)
}

#[cfg(test)]
#[path = "fs_durable_copy_tests.rs"]
mod tests;
