//! Vendor materialization + integrity verification (DEC-316, phase 3). Copies resolved packages into
//! `vendor/<Publisher>/<Name>/` — the read-only third search root the DEC-282 loader already consumes —
//! and turns the resolution into a `phorj.lock`. `phg install` does not re-verify an existing
//! `vendor/`: it rebuilds it from freshly fetched sources, and each fetched tree's SHA-256 must match
//! the lock (`pm::pin`) — a moved tag or a vanished registry version is refused until `phg update`.

use crate::pm::fetch::{copy_tree, tree_hash};
use crate::pm::lockfile::LockFile;
use crate::pm::resolve::Resolved;
use std::path::Path;

/// Copy every resolved package's staged tree into `vendor/<Publisher>/<Name>/` (replacing any prior
/// copy). The staged trees have already had `.git` stripped and been integrity-hashed by `pm::fetch`.
pub fn materialize(resolved: &[Resolved], vendor_dir: &Path) -> Result<(), String> {
    for r in resolved {
        clear(vendor_dir, &r.locked.name)?;
        let dst = pkg_dir(vendor_dir, &r.locked.name)?;
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("vendor mkdir: {e}"))?;
        }
        copy_tree(&r.dir, &dst)?;
    }
    Ok(())
}

/// Refuse `path` when it is a link that leads out of `project`, or nowhere. A project may come with links,
/// as with any file: through one, a write or a removal would reach a file of someone else's.
pub(super) fn stays_inside(project: &Path, path: &Path) -> Result<(), String> {
    let is_link = path.symlink_metadata().is_ok_and(|m| m.is_symlink());
    let inside = || {
        let (project, path) = (project.canonicalize().ok()?, path.canonicalize().ok()?);
        Some(path != project && path.starts_with(project))
    };
    if is_link && !inside().unwrap_or(false) {
        return Err(format!(
            "`{}` is a link that leads out of the project, so nothing was written there: remove the \
             link first",
            path.display()
        ));
    }
    Ok(())
}

/// Refuse a vendored copy of `name` whose folder, `vendor` or the publisher's in it, is a link out of the
/// project.
pub(super) fn may_vendor(vendor_dir: &Path, name: &str) -> Result<(), String> {
    let dst = pkg_dir(vendor_dir, name)?;
    let project = vendor_dir.parent().unwrap_or(vendor_dir);
    stays_inside(project, vendor_dir)?;
    stays_inside(project, dst.parent().unwrap_or(vendor_dir))
}

/// Remove the vendored copy of `name`, if there is one ([`may_vendor`]).
pub fn clear(vendor_dir: &Path, name: &str) -> Result<(), String> {
    may_vendor(vendor_dir, name)?;
    let dst = pkg_dir(vendor_dir, name)?;
    match std::fs::remove_dir_all(&dst) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("cannot replace `{}`: {e}", dst.display()))
        }
        _ => Ok(()),
    }
}

/// The lock record for a completed resolution.
pub fn build_lock(resolved: &[Resolved]) -> LockFile {
    LockFile {
        packages: resolved.iter().map(|r| r.locked.clone()).collect(),
    }
}

/// Verify every locked package is present in `vendor/` and its tree hash still matches the lock — the
/// reproducible-offline integrity gate. A mismatch is a hard error (never a silent re-fetch).
pub fn verify(vendor_dir: &Path, lock: &LockFile) -> Result<(), String> {
    for p in &lock.packages {
        let dir = pkg_dir(vendor_dir, &p.name)?;
        if !dir.is_dir() {
            return Err(format!(
                "locked package `{}` is not vendored (expected {}) — run `phg install`",
                p.name,
                dir.display()
            ));
        }
        let got = tree_hash(&dir)?;
        if got != p.hash {
            return Err(format!(
                "integrity check failed for `{}`: expected {}, got {} — the vendored tree was modified \
                 or is stale; refusing (re-run `phg install` to re-fetch)",
                p.name, p.hash, got
            ));
        }
    }
    Ok(())
}

fn pkg_dir(vendor_dir: &Path, name: &str) -> Result<std::path::PathBuf, String> {
    let (publisher, pkg) = name
        .split_once('/')
        .ok_or_else(|| format!("bad package name `{name}`"))?;
    Ok(vendor_dir.join(publisher).join(pkg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pm::manifest::Manifest;
    use crate::pm::resolve::resolve;
    use crate::pm::MANIFEST_FILE;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("phorj_pm_vendor_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn write_pkg(dir: &Path, pkg: &str, manifest: Option<&str>) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("mod.phg"), format!("package {pkg};").as_bytes()).unwrap();
        if let Some(m) = manifest {
            std::fs::write(dir.join(MANIFEST_FILE), m).unwrap();
        }
    }

    #[test]
    fn materialize_lock_and_verify_roundtrip() {
        let base = tmp("proj");
        write_pkg(&base.join("pkgs/B"), "Acme.B", None);
        write_pkg(
            &base.join("pkgs/A"),
            "Acme.A",
            Some(r#"{"name":"Acme/A","require":{"Acme/B":{"path":"../B"}}}"#),
        );
        let root = Manifest::parse(
            r#"{"name":"Acme/App","require":{"Acme/A":{"path":"pkgs/A"},"Acme/B":{"path":"pkgs/B"}}}"#,
        )
        .unwrap();
        let resolved = resolve(&root, &base, &base.join("stage"), None).unwrap();

        let vendor = base.join("vendor");
        materialize(&resolved, &vendor).unwrap();
        assert!(vendor.join("Acme/A/mod.phg").exists());
        assert!(vendor.join("Acme/B/mod.phg").exists());

        let lock = build_lock(&resolved);
        assert_eq!(lock.packages.len(), 2);
        // A fresh vendor tree verifies clean.
        verify(&vendor, &lock).unwrap();

        // Tampering a vendored file is caught.
        std::fs::write(
            vendor.join("Acme/B/mod.phg"),
            b"package Acme.B; // tampered",
        )
        .unwrap();
        let err = verify(&vendor, &lock).unwrap_err();
        assert!(err.contains("integrity check failed"), "got: {err}");

        // A missing package is caught.
        std::fs::remove_dir_all(vendor.join("Acme/B")).unwrap();
        assert!(verify(&vendor, &lock).unwrap_err().contains("not vendored"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_vendor_folder_is_followed_only_inside_the_project() {
        use std::os::unix::fs::symlink;
        let base = tmp("linked");
        let project = base.join("project");
        for keep in ["other/Acme/B", "project/deps/Acme/B"] {
            write_pkg(&base.join(keep), "Acme.B", None);
        }
        let kept = base.join("other/Acme/B/mod.phg");
        for (link, to) in [
            ("vendor", "../other"),
            ("vendor", ".."),
            ("vendor", "."),
            ("vendor", "nowhere"),
            ("vendor/Acme", "../../other/Acme"),
        ] {
            if link != "vendor" {
                std::fs::create_dir_all(project.join("vendor")).unwrap();
            }
            symlink(to, project.join(link)).unwrap();
            let err = clear(&project.join("vendor"), "Acme/B").expect_err(to);
            assert!(err.contains("leads out of the project"), "{to}: {err}");
            assert!(kept.exists(), "{to}");
            std::fs::remove_file(project.join(link)).unwrap();
        }
        std::fs::remove_dir(project.join("vendor")).unwrap();
        // A link to a folder of the project is the project's own arrangement, and a package's own folder
        // that is a link is replaced, not entered.
        symlink("deps", project.join("vendor")).unwrap();
        clear(&project.join("vendor"), "Acme/B").unwrap();
        assert!(!project.join("deps/Acme/B").exists());
        symlink("../../../other/Acme/B", project.join("deps/Acme/B")).unwrap();
        clear(&project.join("vendor"), "Acme/B").unwrap();
        assert!(kept.exists() && project.join("deps/Acme/B").symlink_metadata().is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
