//! `Core.FileSystemModule` — the native bodies (M-Decomp split from `fs.rs`, Invariant 13): the
//! `FileSystemResult` wrap helpers and the per-native `*_inner` implementations the `fs.rs` registry rows call.

use super::fs_error::{classify, marker, NOT_UTF8};
use super::read::read_file;
use crate::value::faults::FAULT_OUT_OF_MEMORY;
use crate::value::{alloc, EnumVal, Payload, Value};
use std::rc::Rc;

pub(super) fn success(v: Value) -> Value {
    Value::Enum(Rc::new(EnumVal {
        ty: "FileSystemResult".into(),
        variant: "Ok".into(),
        payload: Payload::One(v),
    }))
}

pub(super) fn failure(msg: String) -> Value {
    Value::Enum(Rc::new(EnumVal {
        ty: "FileSystemResult".into(),
        variant: "Err".into(),
        payload: Payload::One(Value::Str(msg.into())),
    }))
}

/// What the operation gave or its failure as a `FileSystemResult`; no memory is a fault, not a failure.
pub(super) fn wrap(inner: Result<Value, String>) -> Result<Value, String> {
    match inner {
        Ok(v) => Ok(success(v)),
        Err(msg) if msg == FAULT_OUT_OF_MEMORY => Err(msg),
        Err(msg) => Ok(failure(msg)),
    }
}

pub(super) fn one_path<'a>(args: &'a [Value], who: &str) -> Result<&'a str, String> {
    match args {
        [Value::Str(p)] => {
            alloc::admit::<[u8; 4]>(p.len())?; // copies for the system and for a message
            Ok(p.as_str())
        }
        _ => Err(format!(
            "Core.FileSystemModule.__{who} expects (string path)"
        )),
    }
}

pub(super) fn two_paths<'a>(args: &'a [Value], who: &str) -> Result<(&'a str, &'a str), String> {
    match args {
        [Value::Str(a), Value::Str(b)] => {
            alloc::admit::<[u8; 4]>(a.len().saturating_add(b.len()))?;
            Ok((a.as_str(), b.as_str()))
        }
        _ => Err(format!(
            "Core.FileSystemModule.__{who} expects (string, string)"
        )),
    }
}

// ── File bodies ──────────────────────────────────────────────────────────────────────────────────────

pub(super) fn read_text_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "readText")?;
    match read_file(p)? {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(s) => Ok(Value::Str(s.into())),
            Err(_) => Err(marker("FileSystemIoError", "readText", p, NOT_UTF8)),
        },
        Err(e) => Err(classify("readText", p, &e)),
    }
}

pub(super) fn read_bytes_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "readBytes")?;
    read_file(p)?
        .map(|b| Value::Bytes(Rc::new(b)))
        .map_err(|e| classify("readBytes", p, &e))
}

pub(super) fn write_text_inner(args: &[Value]) -> Result<Value, String> {
    let (p, contents) = match args {
        [Value::Str(p), Value::Str(c)] => (p.as_str(), c.as_str()),
        _ => return Err("Core.FileSystemModule.__writeText expects (string, string)".into()),
    };
    std::fs::write(p, contents)
        .map(|()| Value::Null)
        .map_err(|e| classify("writeText", p, &e))
}

pub(super) fn write_bytes_inner(args: &[Value]) -> Result<Value, String> {
    let (p, contents) = match args {
        [Value::Str(p), Value::Bytes(b)] => (p.as_str(), b),
        _ => return Err("Core.FileSystemModule.__writeBytes expects (string, bytes)".into()),
    };
    std::fs::write(p, &**contents)
        .map(|()| Value::Null)
        .map_err(|e| classify("writeBytes", p, &e))
}

pub(super) fn append_text_inner(args: &[Value]) -> Result<Value, String> {
    use std::io::Write as _;
    let (p, contents) = match args {
        [Value::Str(p), Value::Str(c)] => (p.as_str(), c.as_str()),
        _ => return Err("Core.FileSystemModule.__appendText expects (string, string)".into()),
    };
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
        .and_then(|mut f| f.write_all(contents.as_bytes()))
        .map(|()| Value::Null)
        .map_err(|e| classify("appendText", p, &e))
}

/// `std::fs::copy`, but a file copied onto itself keeps its text: opening it to write would empty it.
pub(in crate::native) fn copy_file(from: &str, to: &str) -> std::io::Result<u64> {
    if let (Ok(source), Ok(target)) = (std::fs::metadata(from), std::fs::metadata(to)) {
        if source.is_file() && one_file((from, &source), (to, &target)) {
            return std::fs::File::open(from)?.metadata().map(|m| m.len());
        }
    }
    std::fs::copy(from, to)
}

/// Whether the two names lead to one file.
#[cfg(unix)]
fn one_file(a: (&str, &std::fs::Metadata), b: (&str, &std::fs::Metadata)) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.1.dev(), a.1.ino()) == (b.1.dev(), b.1.ino())
}
#[cfg(not(unix))]
fn one_file(a: (&str, &std::fs::Metadata), b: (&str, &std::fs::Metadata)) -> bool {
    std::fs::canonicalize(a.0).is_ok_and(|p| std::fs::canonicalize(b.0).is_ok_and(|q| p == q))
}

pub(super) fn copy_inner(args: &[Value]) -> Result<Value, String> {
    let (from, to) = two_paths(args, "copy")?;
    copy_file(from, to).map(|_| Value::Null).map_err(|e| {
        // The one failure of `std::fs::copy` the system has no code for, but for a NUL byte.
        let own = e.kind() == std::io::ErrorKind::InvalidInput && e.raw_os_error().is_none();
        match own && !from.contains('\0') && !to.contains('\0') {
            true => marker("FileSystemIoError", "copy", from, "not a regular file"),
            false => classify("copy", from, &e),
        }
    })
}

pub(super) fn move_inner(args: &[Value]) -> Result<Value, String> {
    let (from, to) = two_paths(args, "move")?;
    std::fs::rename(from, to)
        .map(|()| Value::Null)
        .map_err(|e| classify("move", from, &e))
}

pub(super) fn delete_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "delete")?;
    std::fs::remove_file(p)
        .map(|()| Value::Null)
        .map_err(|e| classify("delete", p, &e))
}

pub(super) fn size_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "size")?;
    std::fs::metadata(p)
        .map(|m| Value::Int(i64::try_from(m.len()).unwrap_or(i64::MAX)))
        .map_err(|e| classify("size", p, &e))
}

pub(super) fn exists_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "exists")?;
    Ok(Value::Bool(std::path::Path::new(p).exists()))
}

pub(super) fn is_file_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "isFile")?;
    Ok(Value::Bool(std::path::Path::new(p).is_file()))
}

pub(super) fn is_dir_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "isDir")?;
    Ok(Value::Bool(std::path::Path::new(p).is_dir()))
}

// ── Directory bodies ─────────────────────────────────────────────────────────────────────────────────

pub(super) fn create_dir_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "createDir")?;
    super::fs_mode::named("createDir", p)?;
    // `a/.` is `a`: `create_dir_all` looks for `a/.` before `a` exists.
    let whole: std::path::PathBuf = std::path::Path::new(p).components().collect();
    std::fs::create_dir_all(whole)
        .map(|()| Value::Null)
        .map_err(|e| classify("createDir", p, &e))
}

pub(super) fn remove_dir_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "removeDir")?;
    std::fs::remove_dir(p)
        .map(|()| Value::Null)
        .map_err(|e| classify("removeDir", p, &e))
}

/// `removeDirAll` — the RECURSIVE delete. Deliberately named loudly (never `removeDir`'s behavior);
/// refuses `/`, `.` and `..` outright (a cheap footgun net; the OS permission model is the real gate).
pub(super) fn remove_dir_all_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "removeDirAll")?;
    // The root, the current folder or one above a folder it names, however it is spelled: `./`, `d/..`.
    if std::path::Path::new(p).file_name().is_none() {
        let why = "refused, it is the root, the current folder or one above";
        return Err(marker("PermissionDenied", "removeDirAll", p, why));
    }
    std::fs::remove_dir_all(p)
        .map(|()| Value::Null)
        .map_err(|e| classify("removeDirAll", p, &e))
}

/// `listDir` — the ENTRY NAMES of one directory, SORTED (determinism: directory iteration order is
/// OS-dependent; a sorted listing is reproducible).
pub(super) fn list_dir_inner(args: &[Value]) -> Result<Value, String> {
    let p = one_path(args, "listDir")?;
    let rd = std::fs::read_dir(p).map_err(|e| classify("listDir", p, &e))?;
    let mut names: Vec<String> = Vec::new();
    for entry in rd {
        let entry = entry.map_err(|e| classify("listDir", p, &e))?;
        push_name(&mut names, entry.file_name().to_string_lossy().into_owned())?;
    }
    sorted_names(names)
}

/// One more name of a listing, whose length a directory chooses.
fn push_name(names: &mut Vec<String>, name: String) -> Result<(), String> {
    alloc::admit::<u8>(name.len() + HEADERS)?;
    alloc::push(names, name)
}

/// What the allocator and a heap text take around the bytes of a name.
const HEADERS: usize = 64;

/// The names in order, as a list.
fn sorted_names(mut names: Vec<String>) -> Result<Value, String> {
    names.sort_unstable();
    let list = names.into_iter().map(|n| Value::Str(n.into()));
    Ok(Value::List(Rc::new(alloc::collect(
        list.len(),
        HEADERS,
        list,
    )?)))
}

/// The directories a walk has entered.
#[derive(Default)]
struct Entered {
    /// The paths entered with each file identity. Two paths of one identity may still be two
    /// directories (one directory mounted at both), so a second one is compared by its real path.
    #[cfg(unix)]
    by_id: std::collections::HashMap<(u64, u64), Vec<std::path::PathBuf>>,
    #[cfg(not(unix))]
    real: std::collections::HashSet<std::path::PathBuf>,
}

impl Entered {
    /// `None` when `p` is no directory (a link that leads nowhere included), else whether this is the
    /// first time the walk meets it. On Unix one look at the path answers both questions, and only
    /// a directory met again costs its real path.
    #[cfg(unix)]
    fn enter(&mut self, p: &std::path::Path) -> std::io::Result<Option<bool>> {
        use std::os::unix::fs::MetadataExt;
        let Some(m) = std::fs::metadata(p).ok().filter(|m| m.is_dir()) else {
            return Ok(None);
        };
        let met = self.by_id.entry((m.dev(), m.ino())).or_default();
        if !met.is_empty() {
            let real = std::fs::canonicalize(p)?;
            for q in met.iter() {
                if std::fs::canonicalize(q)? == real {
                    return Ok(Some(false));
                }
            }
        }
        met.push(p.to_path_buf());
        Ok(Some(true))
    }
    #[cfg(not(unix))]
    fn enter(&mut self, p: &std::path::Path) -> std::io::Result<Option<bool>> {
        if !p.is_dir() {
            return Ok(None);
        }
        Ok(Some(self.real.insert(std::fs::canonicalize(p)?)))
    }
}

/// `walk` — every FILE under a root, recursive, as `/`-joined paths RELATIVE to the root, sorted.
/// Walks `dir` in name order. Links are followed, but each real directory is entered once: a
/// directory already seen under any path (a loop back to an ancestor, or a second link to
/// a directory walked before) is skipped and not listed.
fn walk_into(
    root: &str,
    dir: &std::path::Path,
    rel: &str,
    entered: &mut Entered,
    out: &mut Vec<String>,
) -> Result<(), String> {
    // The listing says what each entry is; only a directory or a link needs a look of its own.
    let mut names: Vec<(std::ffi::OsString, bool)> = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| classify("walk", root, &e))? {
        let entry = entry.map_err(|e| classify("walk", root, &e))?;
        let plain = entry
            .file_type()
            .is_ok_and(|t| !t.is_dir() && !t.is_symlink());
        let name = entry.file_name();
        alloc::admit::<u8>(name.len() + HEADERS)?;
        alloc::push(&mut names, (name, plain))?;
    }
    names.sort();
    for (name, plain) in names {
        let shown = name.to_string_lossy();
        let child_rel = if rel.is_empty() {
            shown.into_owned()
        } else {
            format!("{rel}/{shown}")
        };
        if plain {
            push_name(out, child_rel)?;
            continue;
        }
        let path = dir.join(&name);
        match entered
            .enter(&path)
            .map_err(|e| classify("walk", root, &e))?
        {
            Some(true) => walk_into(root, &path, &child_rel, entered, out)?,
            Some(false) => {}
            None => push_name(out, child_rel)?,
        }
    }
    Ok(())
}

pub(super) fn walk_inner(args: &[Value]) -> Result<Value, String> {
    let root = one_path(args, "walk")?;
    let mut out: Vec<String> = Vec::new();
    let mut entered = Entered::default();
    let start = std::path::PathBuf::from(root);
    let first = entered.enter(&start);
    first.map_err(|e| classify("walk", root, &e))?;
    walk_into(root, &start, "", &mut entered, &mut out)?;
    sorted_names(out)
}

pub(super) fn temp_dir_inner(args: &[Value]) -> Result<Value, String> {
    if !args.is_empty() {
        return Err("Core.FileSystemModule.__tempDir expects no arguments".into());
    }
    Ok(Value::Str(
        std::env::temp_dir().to_string_lossy().into_owned().into(),
    ))
}
