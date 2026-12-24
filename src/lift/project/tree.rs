//! Directory lift — the BOUNDARY: a lift reads regular files whose real path is inside the project
//! directory it was given, and nothing else.
//!
//! Two things name files from inside a project that are not in it: a path in `composer.json` (absolute,
//! or with `..`) and a symbolic link. Both are data of the project being lifted, and the content of what
//! they name would end up in the draft — so neither is followed out of the directory. What was left out
//! is reported, never dropped in silence.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) struct Tree {
    /// The directory as the caller named it: every path the lift handles starts with it.
    pub(super) root: PathBuf,
    /// Its real path, the prefix every readable file's real path must have.
    real: PathBuf,
    /// What the project holds or names and the lift did not read.
    unread: RefCell<BTreeMap<PathBuf, Unread>>,
}

/// Why something was not read.
#[derive(Clone, Copy)]
pub(super) enum Unread {
    Outside,
    /// A pipe, a device, a socket or a folder where a file is due: opening one blocks or never ends.
    NotAFile,
    NotText,
    TooDeep,
}

impl Unread {
    pub(super) fn reason(self) -> &'static str {
        match self {
            Unread::Outside => {
                "leads outside the project directory, so it was not read — copy it into the project, or \
                 lift the directory that holds both"
            }
            Unread::NotAFile => "is not a regular file, so it was not read",
            Unread::NotText => "is not UTF-8 text, so it was not read",
            Unread::TooDeep => "is a folder too many levels down, so nothing in it was read",
        }
    }
}

impl Tree {
    pub(super) fn open(root: &Path) -> Result<Tree, String> {
        let real = std::fs::canonicalize(root)
            .map_err(|e| format!("cannot read `{}`: {e}", root.display()))?;
        Ok(Tree {
            root: root.to_path_buf(),
            real,
            unread: RefCell::default(),
        })
    }

    /// Where a path from `composer.json` leads, spelled below [`Self::root`] and without links or `..`,
    /// so one directory has one name. `None` when nothing is there, or when it is outside (recorded).
    pub(super) fn declared(&self, rel: &str) -> Option<PathBuf> {
        // `join` with an absolute path IS that path, which is how one is caught below.
        let named = self.root.join(rel);
        let below = self.below(&named)?;
        if below.is_none() {
            self.leave_out(&named, Unread::Outside);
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
            Some(Some(_)) => {
                let file = path.is_file();
                if !file && path.extension().is_some_and(|e| e == "php") {
                    self.leave_out(path, Unread::NotAFile);
                }
                file
            }
            Some(None) => {
                // Only what would have been looked at as PHP: by its extension, or for want of one.
                if path.extension().is_none_or(|e| e == "php") {
                    self.leave_out(path, Unread::Outside);
                }
                false
            }
        }
    }

    /// The text of a file the project keeps at a fixed place, or `None` when it has none inside the root.
    pub(super) fn read(&self, rel: &str) -> Option<String> {
        let path = self.root.join(rel);
        let why = match self.below(&path)? {
            None => Unread::Outside,
            Some(_) if !path.is_file() => Unread::NotAFile,
            Some(_) => match std::fs::read_to_string(&path) {
                Ok(text) => return Some(text),
                Err(_) => Unread::NotText,
            },
        };
        self.leave_out(&path, why);
        None
    }

    /// A link to a folder is not entered. One inside the project is walked under its own name.
    pub(super) fn skip_linked_folder(&self, path: &Path) {
        if matches!(self.below(path), Some(None)) {
            self.leave_out(path, Unread::Outside);
        }
    }

    pub(super) fn leave_out(&self, path: &Path, why: Unread) {
        self.unread.borrow_mut().insert(path.to_path_buf(), why);
    }

    /// Everything left out, in order.
    pub(super) fn unread(&self) -> Vec<(PathBuf, Unread)> {
        let all = self.unread.borrow();
        all.iter().map(|(p, why)| (p.clone(), *why)).collect()
    }
}
