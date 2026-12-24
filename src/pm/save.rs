//! `phorj.json` and `phorj.lock` are replaced whole or not at all: the new text goes to a file beside the
//! old one, which then takes its name. A full disk or a kill leaves the old file as it was.

use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Replace the text of `path`; the error names the file.
pub(super) fn replace(path: &Path, text: &str) -> Result<(), String> {
    replace_with(path, &mut |f| f.write_all(text.as_bytes())).map_err(|e| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        format!("cannot write {name}: {e}")
    })
}

fn replace_with(
    path: &Path,
    fill: &mut dyn FnMut(&mut File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    // A link stays a link: the file it names is the one replaced.
    let target = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(e) if e.kind() == ErrorKind::NotFound && !path.is_symlink() => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    // A file this user may not write is refused, though its folder would allow the rename.
    let mode = match OpenOptions::new().write(true).open(&target) {
        Ok(f) => Some(f.metadata()?.permissions()),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let (tmp, mut file) = beside(&target)?;
    let done = fill(&mut file)
        .and_then(|()| mode.map_or(Ok(()), |m| file.set_permissions(m)))
        .and_then(|()| file.sync_all());
    drop(file);
    let done = done.and_then(|()| std::fs::rename(&tmp, &target));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp); // the first failure is the one to report
    }
    done
}

/// A new, empty file in the folder of `target`.
fn beside(target: &Path) -> std::io::Result<(PathBuf, File)> {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    for n in 0..100 {
        let tmp = target.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(Error::other("no free name for a file beside it"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("phorj_pm_save_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn entries(dir: &Path) -> usize {
        std::fs::read_dir(dir).unwrap().count()
    }

    #[test]
    fn a_write_that_stops_midway_leaves_the_old_file() {
        let dir = folder("midway");
        let path = dir.join("phorj.json");
        std::fs::write(&path, "{\"old\": 1}").unwrap();
        let stopped = replace_with(&path, &mut |f| {
            f.write_all(b"{\"ne")?;
            Err(Error::from(ErrorKind::StorageFull))
        });
        assert_eq!(stopped.unwrap_err().kind(), ErrorKind::StorageFull);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"old\": 1}");
        assert_eq!(entries(&dir), 1);
        replace(&path, "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
        replace(&dir.join("phorj.lock"), "[]").unwrap();
        assert_eq!(entries(&dir), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_and_the_mode_are_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("link");
        let real = dir.join("real.json");
        let path = dir.join("phorj.json");
        std::fs::write(&real, "{}").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink("real.json", &path).unwrap();
        replace(&path, "[]").unwrap();
        assert!(path.is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "[]");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(entries(&dir), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
