//! The loader's one door to the disk (DEC-746 (1a)). Every question the loader asks the file system
//! goes through here, in one of three modes:
//! - **disk** (the default: `phg run`, `check`, the LSP): ask the disk;
//! - **record** (`phg build`): ask the disk and note each positive answer, so the build can pack them;
//! - **replay** (a binary built from a project): answer from the packed archive only, under the root
//!   [`REPLAY_ROOT`]; anything not packed is absent, as it was absent (or unread) at build time.
//!
//! The record and replay state is process-wide, not thread-local: the pipeline loads on a worker
//! thread (`on_deep_stack`). Only `phg build` records and only a built binary replays.

use crate::bundle::archive::{Archive, Listing};
use crate::diagnostic::one_line;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The directory a replayed archive's paths live under (relative, so it reads the same on every OS
/// and names nothing of the build machine).
pub const REPLAY_ROOT: &str = "app";

#[derive(Default)]
struct Recording {
    files: BTreeMap<PathBuf, String>,
    dirs: BTreeSet<PathBuf>,
    listings: BTreeMap<(Listing, PathBuf), Vec<PathBuf>>,
    canonical: BTreeMap<PathBuf, PathBuf>,
}

struct Replay {
    archive: Archive,
    /// Every directory that holds a packed file, the root (`""`) included.
    known_dirs: BTreeSet<String>,
}

static RECORDING: Mutex<Option<Recording>> = Mutex::new(None);
static REPLAY: OnceLock<Replay> = OnceLock::new();

#[path = "vfs_keys.rs"]
mod keys;
use keys::{key, replay_path};

fn recording() -> std::sync::MutexGuard<'static, Option<Recording>> {
    // A poisoned lock means a panic mid-record; the data is plain maps, still consistent.
    RECORDING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Read a file the program is made of.
pub(super) fn read_file(path: &Path) -> Result<String, String> {
    if let Some(r) = REPLAY.get() {
        return key(path)
            .and_then(|k| r.archive.files.get(&k).cloned())
            .ok_or_else(|| {
                format!(
                    "cannot read {}: not packed in this binary",
                    one_line(path.display())
                )
            });
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", one_line(path.display())))?;
    if let Some(rec) = recording().as_mut() {
        rec.files.insert(path.to_path_buf(), text.clone());
    }
    Ok(text)
}

/// Read a file only to peek its `package` line (the declaration index). Not recorded: a file the
/// program does not load is not packed, and the replayed index never lists it.
pub(super) fn read_for_peek(path: &Path) -> Option<String> {
    if let Some(r) = REPLAY.get() {
        return r.archive.files.get(&key(path)?).cloned();
    }
    std::fs::read_to_string(path).ok()
}

pub(super) fn is_dir(path: &Path) -> bool {
    if let Some(r) = REPLAY.get() {
        return key(path).is_some_and(|k| r.archive.dirs.contains(&k));
    }
    let yes = path.is_dir();
    if yes {
        if let Some(rec) = recording().as_mut() {
            rec.dirs.insert(path.to_path_buf());
        }
    }
    yes
}

/// A directory listing, sorted: every ordinary `*.phg` under `dir` ([`Listing::Sources`]), every
/// `*.d.phg` under it ([`Listing::Decls`]), or the `*.d.phg` directly in it ([`Listing::LocalDecls`]).
/// A directory that is not there lists nothing.
pub(super) fn listing(kind: Listing, dir: &Path) -> Result<Vec<PathBuf>, String> {
    if let Some(r) = REPLAY.get() {
        let Some(k) = key(dir) else {
            return Ok(Vec::new());
        };
        let files = r
            .archive
            .listings
            .get(&(kind, k))
            .cloned()
            .unwrap_or_default();
        return Ok(files.iter().map(|f| replay_path(f)).collect());
    }
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    match kind {
        Listing::Sources if dir.is_dir() => walk(dir, &mut found, &mut seen, &|p| {
            p.extension().and_then(|s| s.to_str()) == Some("phg") && !super::fs::is_decl_file(p)
        })?,
        Listing::Decls if dir.is_dir() => {
            walk(dir, &mut found, &mut seen, &super::fs::is_decl_file)?
        }
        Listing::LocalDecls => {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_file() && p.to_string_lossy().ends_with(".d.phg") {
                        found.push(p);
                    }
                }
            }
        }
        _ => {}
    }
    found.sort();
    if let Some(rec) = recording().as_mut() {
        rec.listings
            .insert((kind, dir.to_path_buf()), found.clone());
    }
    Ok(found)
}

/// The recursive `.phg` walk: every file under `dir` that `keep` accepts, in path order. Symbolic
/// links are followed, but each real directory is entered once (`seen` holds canonical paths): a
/// link back to an ancestor, or many links to one directory, would otherwise never finish.
fn walk(
    dir: &Path,
    out: &mut Vec<PathBuf>,
    seen: &mut std::collections::HashSet<PathBuf>,
    keep: &dyn Fn(&Path) -> bool,
) -> Result<(), String> {
    let real = std::fs::canonicalize(dir)
        .map_err(|e| format!("cannot read directory {}: {e}", one_line(dir.display())))?;
    if !seen.insert(real) {
        return Ok(());
    }
    let rd = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read directory {}: {e}", one_line(dir.display())))?;
    let mut entries: Vec<PathBuf> = Vec::new();
    for e in rd {
        let e =
            e.map_err(|e| format!("cannot read an entry in {}: {e}", one_line(dir.display())))?;
        entries.push(e.path());
    }
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out, seen, keep)?;
        } else if keep(&p) {
            out.push(p);
        }
    }
    Ok(())
}

/// `Path::canonicalize`, as an option. At replay a packed path is its own canonical form unless the
/// build recorded otherwise (a symbolic link inside the app root).
pub(super) fn canonicalize(path: &Path) -> Option<PathBuf> {
    if let Some(r) = REPLAY.get() {
        let k = key(path)?;
        if let Some(to) = r.archive.canonical.get(&k) {
            return Some(replay_path(to));
        }
        let known = r.archive.files.contains_key(&k) || r.known_dirs.contains(&k);
        return known.then(|| replay_path(&k));
    }
    let canon = path.canonicalize().ok()?;
    if canon != path {
        if let Some(rec) = recording().as_mut() {
            rec.canonical.insert(path.to_path_buf(), canon.clone());
        }
    }
    Some(canon)
}

/// Load `entry` (an absolute, canonical path) while recording, and return the unit and the archive a
/// binary needs to load it again. Refuses a program that reaches a file outside its application
/// folder (through a symbolic link), so the build machine's directories never enter the binary.
pub fn load_recorded(entry: &Path) -> Result<(super::Unit, Archive), String> {
    *recording() = Some(Recording::default());
    let loaded = super::load(entry);
    let rec = recording().take().unwrap_or_default();
    let unit = loaded?;
    let archive = pack(entry, rec)?;
    Ok((unit, archive))
}

/// The application folder: the parent of the `src/` or `vendor/` the loader found, else the entry's
/// directory.
fn app_root(entry: &Path, rec: &Recording) -> PathBuf {
    rec.dirs
        .iter()
        .find_map(|d| d.parent().map(Path::to_path_buf))
        .or_else(|| entry.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

fn pack(entry: &Path, rec: Recording) -> Result<Archive, String> {
    let root = app_root(entry, &rec);
    let rel = |p: &Path| -> Result<String, String> {
        let r = p.strip_prefix(&root).map_err(|_| {
            format!(
                "phg build: {} lies outside the application folder {} (through a symbolic link?); \
                 a built binary carries only the files under that folder",
                one_line(p.display()),
                one_line(root.display())
            )
        })?;
        let mut parts = Vec::new();
        for c in r.components() {
            match c {
                std::path::Component::Normal(s) => parts.push(s.to_str().ok_or_else(|| {
                    format!("phg build: {} is not a UTF-8 path", one_line(p.display()))
                })?),
                _ => {
                    return Err(format!(
                        "phg build: cannot pack the path {}",
                        one_line(p.display())
                    ))
                }
            }
        }
        Ok(parts.join("/"))
    };
    let mut a = Archive {
        entry: rel(entry)?,
        ..Archive::default()
    };
    for (p, text) in &rec.files {
        a.files.insert(rel(p)?, text.clone());
    }
    for d in &rec.dirs {
        a.dirs.insert(rel(d)?);
    }
    // A listing keeps only the files the program is made of: a file the index merely peeked is
    // never read at replay, and leaving it out keeps unrelated file names out of the binary.
    for ((kind, dir), files) in &rec.listings {
        let kept: Vec<String> = files
            .iter()
            .filter(|f| rec.files.contains_key(*f))
            .map(|f| rel(f))
            .collect::<Result<_, _>>()?;
        a.listings.insert((*kind, rel(dir)?), kept);
    }
    // A canonical answer matters only for a path the replay can ask about: a packed file, a known
    // directory, a listed directory, the root. One that leads out of the folder refuses the build.
    let asked = |p: &PathBuf| {
        rec.files.contains_key(p)
            || rec.dirs.contains(p)
            || rec.listings.keys().any(|(_, d)| d == p)
            || p == &root
    };
    for (from, to) in &rec.canonical {
        if asked(from) {
            a.canonical.insert(rel(from)?, rel(to)?);
        }
    }
    Ok(a)
}

/// Make this process answer every loader question from `archive`, and return the entry's path to
/// load. Called once, by a built binary, before it loads its program.
pub fn install_replay(archive: Archive) -> PathBuf {
    let mut known_dirs = BTreeSet::from([String::new()]);
    for f in archive.files.keys() {
        let mut at = f.as_str();
        while let Some(i) = at.rfind('/') {
            at = &at[..i];
            known_dirs.insert(at.to_string());
        }
    }
    known_dirs.extend(archive.dirs.iter().cloned());
    let entry = replay_path(&archive.entry);
    let _ = REPLAY.set(Replay {
        archive,
        known_dirs,
    });
    entry
}

#[cfg(test)]
#[path = "vfs_tests.rs"]
mod tests;
