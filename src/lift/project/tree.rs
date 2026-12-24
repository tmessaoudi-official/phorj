//! Directory lift — the BOUNDARY: a lift reads regular files whose real path is inside the project
//! directory it was given, and nothing else.
//!
//! Two things name files from inside a project that are not in it: a path in `composer.json` (absolute,
//! or with `..`) and a symbolic link. Both are data of the project being lifted, and the content of what
//! they name would end up in the draft — so neither is followed out of the directory. What was left out
//! is reported, never dropped in silence.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) struct Tree {
    /// The directory as the caller named it: every path the lift handles starts with it.
    pub(super) root: PathBuf,
    /// Its real path, the prefix every readable file's real path must have.
    real: PathBuf,
    /// Paths named by the project that lead out of it.
    outside: RefCell<BTreeSet<PathBuf>>,
}

impl Tree {
    pub(super) fn open(root: &Path) -> Result<Tree, String> {
        let real = std::fs::canonicalize(root)
            .map_err(|e| format!("cannot read `{}`: {e}", root.display()))?;
        Ok(Tree {
            root: root.to_path_buf(),
            real,
            outside: RefCell::default(),
        })
    }

    /// Where a path from `composer.json` leads, spelled below [`Self::root`] and without links or `..`,
    /// so one directory has one name. `None` when nothing is there, or when it is outside (recorded).
    pub(super) fn declared(&self, rel: &str) -> Option<PathBuf> {
        // `join` with an absolute path IS that path, which is how one is caught below.
        let named = self.root.join(rel);
        let below = self.below(&named)?;
        if below.is_none() {
            self.outside.borrow_mut().insert(named);
        }
        below
    }

    /// Whether `path` is `declared` by composer or inside it. Asks only, so nothing is recorded.
    pub(super) fn is_within(&self, path: &Path, declared: &str) -> bool {
        self.below(&self.root.join(declared))
            .flatten()
            .is_some_and(|d| path.starts_with(d))
    }

    /// `None`: nothing there. `Some(None)`: outside. `Some(Some(p))`: `p`, below the root.
    fn below(&self, path: &Path) -> Option<Option<PathBuf>> {
        let real = std::fs::canonicalize(path).ok()?;
        Some(
            real.strip_prefix(&self.real)
                .ok()
                .map(|rest| self.root.join(rest)),
        )
    }

    /// Whether the lift may open `path`, an entry of a directory it walked: a regular file, itself or
    /// through a link, inside the root. (A pipe or a device would block or never end.) A dangling link
    /// passes: opening it fails, and that failure is reported under the file's name.
    pub(super) fn may_read(&self, path: &Path) -> bool {
        match self.below(path) {
            None => true,
            Some(Some(_)) => path.is_file(),
            Some(None) => {
                // Only what would have been looked at as PHP: by its extension, or for want of one.
                if path.extension().is_none_or(|e| e == "php") {
                    self.outside.borrow_mut().insert(path.to_path_buf());
                }
                false
            }
        }
    }

    /// The text of a file the project keeps at a fixed place, or `None` when it has none inside the root.
    pub(super) fn read(&self, rel: &str) -> Option<String> {
        let path = self.root.join(rel);
        self.below(&path)??;
        // A pipe would block.
        if !path.is_file() {
            return None;
        }
        std::fs::read_to_string(path).ok()
    }

    /// Every path that led out of the project, in order.
    pub(super) fn outside(&self) -> Vec<PathBuf> {
        self.outside.borrow().iter().cloned().collect()
    }
}
