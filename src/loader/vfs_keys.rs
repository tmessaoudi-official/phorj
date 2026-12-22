//! Archive keys of replay paths: pure path arithmetic, no disk access (split out of `vfs.rs`).

use super::REPLAY_ROOT;
use std::path::{Component, Path, PathBuf};

/// The archive key of a replay path: its components under [`REPLAY_ROOT`], `/`-joined. `None` for
/// a path outside that root (an absolute path never names a packed file).
pub(super) fn key(path: &Path) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(s) => parts.push(s.to_str()?),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let (first, rest) = parts.split_first()?;
    (*first == REPLAY_ROOT).then(|| rest.join("/"))
}

/// The replay path of an archive key: the key under [`REPLAY_ROOT`].
pub(super) fn replay_path(key: &str) -> PathBuf {
    if key.is_empty() {
        PathBuf::from(REPLAY_ROOT)
    } else {
        PathBuf::from(format!("{REPLAY_ROOT}/{key}"))
    }
}
