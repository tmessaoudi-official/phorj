//! `Core.FileSystemModule` — the DURABLE file verbs (R3: DEC-652, edges DEC-711..717): `writeAtomic`,
//! `createNew`, `createNewBytes`, `appendDurable` and `linkInfo`. `lockForProcess` lives beside the
//! other locks in `fs_lock.rs`.
//!
//! The contract each verb keeps, and the one the PHP twins in `src/transpile/fs_durable_php.rs`
//! mirror with the same pre-checks:
//! - **`writeAtomic(path, text)`** replaces the file whole or changes nothing: a temp file in the SAME
//!   folder, fsynced, renamed over the target, then the folder fsynced. The replaced file's mode is
//!   kept (DEC-715; a new file gets the umask mode). A missing folder is `NotFound` (DEC-716), a folder
//!   at the path `IsADirectory`. If only the folder fsync fails, the new text IS in place: that is the
//!   distinct `<<NotSynced>>` marker (DEC-712), never a plain failure.
//! - **`createNew(path, text)`** never overwrites and is never partial (DEC-711): the final name is
//!   reserved with O_EXCL as an EMPTY file, the content goes to a temp file (fsynced) that is renamed
//!   onto the reservation, then the folder is fsynced. A crash in between leaves at most an empty
//!   file. An existing name (a dangling symlink included) is `AlreadyExists`.
//! - **`appendDurable(path, text)`** appends and fsyncs, or cuts the file back to its old size (fsynced)
//!   and fails (DEC-714). It never creates the file: a missing one is `NotFound`.
//! - **`linkInfo(path)`** is `lstat`: `[isLink, isFile, size, mode]` of the entry itself, not of a
//!   link's target. On Windows `mode` is derived from the read-only flag (0o444 or 0o666).
//!
//! The fsync and write steps are parameters of the `*_with` bodies so a unit test can make them fail
//! (`fs_durable_tests.rs`): a folder fsync failing after a rename cannot be provoked from outside.

use super::fs_bodies::classify;
use crate::value::Value;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Per-process counter for temp names (`.<name>.tmp-<pid>-<n>`); the pid keeps two processes apart.
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

type Io<T> = std::io::Result<T>;

fn marker(kind: &str, op: &str, path: &str, detail: &str) -> String {
    format!("<<{kind}>>Core.FileSystemModule.{op}: `{path}`: {detail}")
}

fn folder_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The real folder fsync: makes a rename or a new name in `dir` survive a crash. Windows has no folder
/// fsync (its `rename` is already durable through the journal), so there it does nothing.
pub(super) fn sync_folder(dir: &Path) -> Io<()> {
    if cfg!(unix) {
        File::open(dir)?.sync_all()
    } else {
        Ok(())
    }
}

/// The pre-checks both legs share, so a missing folder and a folder at the path classify the same way
/// on the Rust side and in PHP (which exposes no error kind).
fn check_folder(op: &str, path: &str) -> Result<PathBuf, String> {
    let dir = folder_of(Path::new(path));
    if !dir.is_dir() {
        return Err(marker("NotFound", op, path, "its folder does not exist"));
    }
    Ok(dir)
}

/// Create a fresh temp file in `dir`, named after the target so a leftover is recognisable.
fn open_temp(dir: &Path, op: &str, path: &str) -> Result<(PathBuf, File), String> {
    let name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for _ in 0..100 {
        let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{name}.tmp-{}-{n}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            // A leftover of an earlier crash of a process that had the same pid: take the next number.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(classify(op, path, &e)),
        }
    }
    Err(marker(
        "FileSystemIoError",
        op,
        path,
        "no free temporary name",
    ))
}

/// Write `data` to a temp file in `dir` and fsync it; the temp is removed on any failure.
fn temp_with(
    dir: &Path,
    op: &str,
    path: &str,
    data: &[u8],
    keep_mode_of: Option<&Path>,
) -> Result<PathBuf, String> {
    let (tmp, mut f) = open_temp(dir, op, path)?;
    let written = (|| -> Io<()> {
        f.write_all(data)?;
        if let Some(old) = keep_mode_of {
            if let Ok(meta) = std::fs::metadata(old) {
                f.set_permissions(meta.permissions())?;
            }
        }
        f.sync_all()
    })();
    // Closed before the rename: Windows refuses to rename a file that is still open.
    drop(f);
    match written {
        Ok(()) => Ok(tmp),
        Err(e) => {
            remove_quietly(&tmp);
            Err(classify(op, path, &e))
        }
    }
}

/// Remove a file this verb created and is abandoning. Its own failure cannot be reported better than
/// the failure that caused it, which is what the caller returns.
fn remove_quietly(p: &Path) {
    let _ = std::fs::remove_file(p);
}

pub(super) fn text_args<'a>(args: &'a [Value], op: &str) -> Result<(&'a str, &'a [u8]), String> {
    match args {
        [Value::Str(p), Value::Str(t)] => Ok((p.as_str(), t.as_bytes())),
        [Value::Str(p), Value::Bytes(b)] => Ok((p.as_str(), b.as_slice())),
        _ => Err(format!(
            "Core.FileSystemModule.__{op} expects (string path, contents)"
        )),
    }
}

pub(super) fn write_atomic_with(
    path: &str,
    data: &[u8],
    sync: &dyn Fn(&Path) -> Io<()>,
) -> Result<Value, String> {
    const OP: &str = "writeAtomic";
    let dir = check_folder(OP, path)?;
    if Path::new(path).is_dir() {
        return Err(marker("IsADirectory", OP, path, "a folder is at this path"));
    }
    let keep = cfg!(unix).then_some(Path::new(path));
    let tmp = temp_with(&dir, OP, path, data, keep)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        remove_quietly(&tmp);
        return Err(classify(OP, path, &e));
    }
    sync(&dir).map_err(|e| {
        marker(
            "NotSynced",
            OP,
            path,
            &format!("replaced, but its folder fsync failed: {e}"),
        )
    })?;
    Ok(Value::Null)
}

pub(super) fn create_new_with(
    op: &str,
    path: &str,
    data: &[u8],
    sync: &dyn Fn(&Path) -> Io<()>,
) -> Result<Value, String> {
    let dir = check_folder(op, path)?;
    // The reservation: O_EXCL refuses any existing entry, a dangling symlink included.
    let reserved = OpenOptions::new().write(true).create_new(true).open(path);
    drop(reserved.map_err(|e| classify(op, path, &e))?);
    let tmp = match temp_with(&dir, op, path, data, None) {
        Ok(t) => t,
        Err(e) => {
            remove_quietly(Path::new(path));
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&tmp, path) {
        remove_quietly(&tmp);
        remove_quietly(Path::new(path));
        return Err(classify(op, path, &e));
    }
    sync(&dir).map_err(|e| {
        marker(
            "NotSynced",
            op,
            path,
            &format!("created, but its folder fsync failed: {e}"),
        )
    })?;
    Ok(Value::Null)
}

pub(super) fn append_durable_with(
    path: &str,
    data: &[u8],
    write: &mut dyn FnMut(&mut File, &[u8]) -> Io<()>,
) -> Result<Value, String> {
    const OP: &str = "appendDurable";
    let p = Path::new(path);
    if p.is_dir() {
        return Err(marker("IsADirectory", OP, path, "a folder is at this path"));
    }
    if !p.exists() {
        return Err(marker(
            "NotFound",
            OP,
            path,
            "the file does not exist (appendDurable never creates it)",
        ));
    }
    let mut f = OpenOptions::new()
        .append(true)
        .open(p)
        .map_err(|e| classify(OP, path, &e))?;
    let size = f.metadata().map_err(|e| classify(OP, path, &e))?.len();
    let appended = write(&mut f, data).and_then(|()| f.sync_all());
    match appended {
        Ok(()) => Ok(Value::Null),
        Err(e) => {
            let mut msg = classify(OP, path, &e);
            // Cut back through a WRITE handle: an append-only handle lacks the write-data right that
            // truncation needs on Windows.
            drop(f);
            let cut_back = OpenOptions::new()
                .write(true)
                .open(p)
                .and_then(|w| w.set_len(size).and_then(|()| w.sync_all()));
            if let Err(cut) = cut_back {
                msg.push_str(&format!(
                    " (and cutting it back to {size} bytes failed: {cut})"
                ));
            }
            Err(msg)
        }
    }
}

pub(super) fn link_info_inner(args: &[Value]) -> Result<Value, String> {
    const OP: &str = "linkInfo";
    let [Value::Str(path)] = args else {
        return Err("Core.FileSystemModule.__linkInfo expects (string path)".into());
    };
    let meta = std::fs::symlink_metadata(path.as_str()).map_err(|e| classify(OP, path, &e))?;
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        i64::from(meta.permissions().mode() & 0o7777)
    };
    #[cfg(not(unix))]
    let mode = if meta.permissions().readonly() {
        0o444
    } else {
        0o666
    };
    let size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
    let facts = [
        i64::from(meta.file_type().is_symlink()),
        i64::from(meta.file_type().is_file()),
        size,
        mode,
    ];
    Ok(Value::List(Rc::new(
        facts.into_iter().map(Value::Int).collect(),
    )))
}

#[cfg(test)]
#[path = "fs_durable_tests.rs"]
mod tests;
