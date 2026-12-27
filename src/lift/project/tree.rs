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
        let real = std::fs::canonicalize(root).map_err(|e| {
            format!(
                "cannot read `{}`: {e}",
                crate::diagnostic::one_line(root.display())
            )
        })?;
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

    /// The text of `path`. The project may change while it is lifted, so what is judged here is the file
    /// that was opened: a regular one, which is still what the path leads to, inside the root.
    pub(super) fn text(&self, path: &Path) -> Result<String, String> {
        let refused = |why: Unread| why.reason().to_string();
        let mut file = open_at_once(path).map_err(|e| format!("cannot read the file: {e}"))?;
        let opened = file.metadata().map_err(|e| e.to_string())?;
        if !opened.is_file() {
            return Err(refused(Unread::NotAFile));
        }
        let real = std::fs::canonicalize(path).ok();
        let real = real.filter(|p| p.starts_with(&self.real));
        let now = real.and_then(|p| p.symlink_metadata().ok());
        if !now.is_some_and(|now| same_file(&opened, &now)) {
            return Err(refused(Unread::Outside));
        }
        let mut text = String::new();
        std::io::Read::read_to_string(&mut file, &mut text)
            .map_err(|e| format!("cannot read the file: {e}"))?;
        Ok(text)
    }

    /// The text of a file the project keeps at a fixed place, or `None` when it has none inside the root.
    pub(super) fn read(&self, rel: &str) -> Option<String> {
        let path = self.root.join(rel);
        let why = match self.below(&path)? {
            None => Unread::Outside,
            Some(_) if !path.is_file() => Unread::NotAFile,
            Some(_) => match self.text(&path) {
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

/// Open `path` for reading without waiting: a pipe would wait for its writer.
fn open_at_once(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        // `O_NONBLOCK`, which std does not name.
        let flag = if cfg!(target_os = "linux") {
            0o4000
        } else {
            0x4
        };
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, flag);
    }
    options.open(path)
}

#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// std tells no file from another here; that the path still leads to one inside is what is left to ask.
#[cfg(not(unix))]
fn same_file(_: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    b.is_file()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A path that was judged and then changed is judged again when it is read.
    #[test]
    fn what_is_read_is_judged_as_it_is_now() {
        let base = std::env::temp_dir().join(format!("phorj_lift_tree_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("app/src")).unwrap();
        std::fs::write(base.join("secret.php"), "secret").unwrap();
        std::fs::write(base.join("app/src/a.php"), "inside").unwrap();
        let tree = Tree::open(&base.join("app")).unwrap();
        let path = tree.root.join("src/b.php");
        let becomes = |make: &dyn Fn(&Path)| {
            let _ = std::fs::remove_file(&path);
            make(&path);
            tree.text(&path)
        };
        assert!(becomes(&|_| ()).unwrap_err().contains("cannot read"));
        assert_eq!(
            becomes(&|p| symlink("a.php", p).unwrap()).unwrap(),
            "inside"
        );
        let out = becomes(&|p| symlink("../../secret.php", p).unwrap());
        assert!(out.unwrap_err().contains("outside the project"));
        let pipe = becomes(&|p| {
            let made = std::process::Command::new("mkfifo").arg(p).status();
            assert!(made.unwrap().success());
        });
        assert!(pipe.unwrap_err().contains("not a regular file"));
        // The folder itself becomes a link out of the project.
        std::fs::rename(base.join("app/src"), base.join("moved")).unwrap();
        symlink("../moved", base.join("app/src")).unwrap();
        let moved = tree.text(&tree.root.join("src/a.php"));
        assert!(moved.unwrap_err().contains("outside the project"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
