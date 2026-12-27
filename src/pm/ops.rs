//! High-level package-manager operations (DEC-316) — the verbs `phg add/install/update/remove` drive
//! (`crate::pm::ops`). These are the ONLY network-capable package paths; `phg run/check/transpile` stay
//! offline (Invariant 10). Each resolves from `phorj.json`, materializes `vendor/`, and writes the
//! reproducible `phorj.lock`.

use crate::pm::json::Json;
use crate::pm::manifest::{validate_pkg_name, Manifest, SourceSpec};
use crate::pm::manifest_edit;
use crate::pm::resolve::resolve;
use crate::pm::save;
use crate::pm::vendor::{build_lock, clear, materialize, may_vendor, stays_inside, verify};
use crate::pm::{LockFile, LOCK_FILE, MANIFEST_FILE};
use std::path::Path;

/// Outcome of an install-type operation, for the CLI to print.
#[derive(Debug)]
pub struct InstallReport {
    /// `Publisher/Name version`, sorted.
    pub installed: Vec<String>,
}

/// Resolve `phorj.json` → fetch + materialize `vendor/` → write `phorj.lock`, reproducing an
/// existing lock: every git/registry dependency it still governs must come back at its locked commit
/// and tree hash, or the install fails before `vendor/` or the lock is touched (audit A4; `pm::pin`).
/// A dependency whose spec changed in `phorj.json` re-resolves on its own. `add` and `remove` go
/// through here, so they keep every other pin too.
pub fn install(root: &Path) -> Result<InstallReport, String> {
    let lock = read_lock(root)?;
    resolve_and_vendor(root, lock.as_ref())
}

/// `phg update`: re-resolve from `phorj.json` ignoring the old lock, taking the newest satisfying
/// versions, and rewrite `phorj.lock` + `vendor/`. The only verb that accepts a moved tag.
pub fn update(root: &Path) -> Result<InstallReport, String> {
    resolve_and_vendor(root, None)
}

/// The existing lock, if any. One that exists but cannot be read is an error, never "no lock":
/// treating it as absent would silently re-resolve everything it pinned.
fn read_lock(root: &Path) -> Result<Option<LockFile>, String> {
    match std::fs::read_to_string(root.join(LOCK_FILE)) {
        Ok(txt) => LockFile::parse(&txt)
            .map(Some)
            .map_err(|e| format!("{e} — fix {LOCK_FILE}, or run `phg update` to rewrite it")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {LOCK_FILE}: {e}")),
    }
}

fn resolve_and_vendor(root: &Path, lock: Option<&LockFile>) -> Result<InstallReport, String> {
    vendor_all(root, &read_manifest(root)?, lock)
}

/// Install what the edited manifest `doc` requires, then write it: a dependency that cannot be fetched
/// leaves `phorj.json` as it was.
fn install_edited(root: &Path, doc: &Json) -> Result<InstallReport, String> {
    let text = doc.to_pretty();
    let manifest = Manifest::parse(&text)?;
    stays_inside(root, &root.join(MANIFEST_FILE))?;
    let report = vendor_all(root, &manifest, read_lock(root)?.as_ref())?;
    save::replace(&root.join(MANIFEST_FILE), &text)?;
    Ok(report)
}

fn vendor_all(
    root: &Path,
    manifest: &Manifest,
    lock: Option<&LockFile>,
) -> Result<InstallReport, String> {
    let stage = crate::tempdir::private_temp_dir("phorj-pm-stage")?;
    let vendored = vendor_from(manifest, root, &stage, lock);
    let _ = std::fs::remove_dir_all(&stage); // on every path: the stage is ours alone
    let resolved = vendored?;
    let mut installed: Vec<String> = resolved
        .iter()
        .map(|r| format!("{} {}", r.locked.name, r.locked.version))
        .collect();
    installed.sort();
    Ok(InstallReport { installed })
}

fn vendor_from(
    manifest: &Manifest,
    root: &Path,
    stage: &Path,
    lock: Option<&LockFile>,
) -> Result<Vec<crate::pm::resolve::Resolved>, String> {
    stays_inside(root, &root.join(LOCK_FILE))?;
    let file = |name: &str| root.join(name).canonicalize().ok();
    if file(LOCK_FILE).is_some_and(|lock| Some(lock) == file(MANIFEST_FILE)) {
        return Err(format!(
            "`{LOCK_FILE}` is a link to `{MANIFEST_FILE}`, which it would replace: remove the link first"
        ));
    }
    let resolved = resolve(manifest, root, stage, lock)?;
    let vendor = root.join("vendor");
    // Every package is looked at before the first is written, so a refusal leaves `vendor/` as it was.
    for r in &resolved {
        may_vendor(&vendor, &r.locked.name)?;
    }
    materialize(&resolved, &vendor)?;
    let lock = build_lock(&resolved);
    save::replace(&root.join(LOCK_FILE), &lock.to_pretty())?;
    verify(&vendor, &lock)?; // freshly materialized tree must match its own lock
    Ok(resolved)
}

/// Add (or replace) a dependency in `phorj.json`, then install. Creates a minimal manifest if none
/// exists so `phg add` works in a fresh project. One that exists but cannot be read is an error, never
/// "no manifest": treating it as absent would write a new file over it.
pub fn add(root: &Path, name: &str, source: SourceSpec) -> Result<InstallReport, String> {
    validate_pkg_name(name)?;
    let mut doc = match std::fs::read_to_string(root.join(MANIFEST_FILE)) {
        Ok(txt) => parse_checked(&txt)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => manifest_edit::fresh(),
        Err(e) => return Err(format!("cannot read {MANIFEST_FILE}: {e}")),
    };
    manifest_edit::set_dependency(&mut doc, name, &source)?;
    install_edited(root, &doc)
}

/// Remove a dependency from `phorj.json`, drop its vendored tree, then re-resolve.
pub fn remove(root: &Path, name: &str) -> Result<InstallReport, String> {
    let mut doc = parse_checked(&read_manifest_text(root)?)?;
    if !manifest_edit::remove_dependency(&mut doc, name)? {
        return Err(format!("`{name}` is not a dependency in {MANIFEST_FILE}"));
    }
    may_vendor(&root.join("vendor"), name)?;
    let report = install_edited(root, &doc)?;
    clear(&root.join("vendor"), name)?;
    Ok(report)
}

/// Offline integrity check of `vendor/` against `phorj.lock` (no network) — the reproducible gate.
pub fn verify_locked(root: &Path) -> Result<(), String> {
    let txt = std::fs::read_to_string(root.join(LOCK_FILE))
        .map_err(|e| format!("no {LOCK_FILE} to verify against: {e}"))?;
    let lock = LockFile::parse(&txt)?;
    verify(&root.join("vendor"), &lock)
}

fn read_manifest(root: &Path) -> Result<Manifest, String> {
    Manifest::parse(&read_manifest_text(root)?)
}

fn read_manifest_text(root: &Path) -> Result<String, String> {
    std::fs::read_to_string(root.join(MANIFEST_FILE))
        .map_err(|e| format!("no {MANIFEST_FILE} in {}: {e}", root.display()))
}

/// The document an edit works on, once the manifest it holds is known to be valid.
fn parse_checked(txt: &str) -> Result<Json, String> {
    Manifest::parse(txt)?;
    Json::parse(txt).map_err(|e| format!("{MANIFEST_FILE}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("phorj_pm_ops_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    /// A dependency that cannot be had leaves the manifest, the lock and `vendor/` as they were.
    #[test]
    fn an_add_that_fails_changes_nothing() {
        let root = tmp("failed_add");
        std::fs::create_dir_all(root.join("libs/Util")).unwrap();
        std::fs::write(root.join("libs/Util/mod.phg"), b"package Acme.Util;").unwrap();
        let text = r#"{"name":"Acme/App","require":{"Acme/Util":{"path":"libs/Util"}}}"#;
        std::fs::write(root.join(MANIFEST_FILE), text).unwrap();
        install(&root).unwrap();
        let lock = std::fs::read(root.join(LOCK_FILE)).unwrap();
        add(&root, "Acme/Gone", SourceSpec::Path("libs/Gone".into())).unwrap_err();
        assert_eq!(
            std::fs::read_to_string(root.join(MANIFEST_FILE)).unwrap(),
            text
        );
        assert_eq!(std::fs::read(root.join(LOCK_FILE)).unwrap(), lock);
        assert!(root.join("vendor/Acme/Util/mod.phg").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A project may come with links: one that leads out of it is refused before anything is written,
    /// whichever file or folder it stands for, and one that stays inside it is the project's own.
    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_project_is_refused_before_anything_is_written() {
        use std::os::unix::fs::symlink;
        let base = tmp("links");
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("project");
        let util = || SourceSpec::Path("libs/Util".into());
        for lib in ["Util", "Zed"] {
            let dir = root.join("libs").join(lib);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("mod.phg"), format!("package Acme.{lib};")).unwrap();
        }
        let manifest = r#"{"name":"Acme/App","require":{"Acme/Util":{"path":"libs/Util"},"Zed/Zed":{"path":"libs/Zed"}}}"#;
        std::fs::create_dir_all(base.join("other")).unwrap();
        for (link, to, verb) in [
            (LOCK_FILE, "../other/lock", "install"),
            (LOCK_FILE, "../other/lock", "update"),
            (LOCK_FILE, "../other/lock", "remove"),
            (MANIFEST_FILE, "../other/json", "add"),
            (MANIFEST_FILE, "../other/json", "remove"),
            ("vendor/Zed", "../../other", "install"),
            ("vendor/Zed", "../../other", "remove"),
        ] {
            let case = format!("{verb} with {link}");
            for f in [MANIFEST_FILE, LOCK_FILE] {
                let _ = std::fs::remove_file(root.join(f));
            }
            let _ = std::fs::remove_dir_all(root.join("vendor"));
            std::fs::write(root.join(MANIFEST_FILE), manifest).unwrap();
            std::fs::create_dir_all(root.join("vendor")).unwrap();
            let (json, lock) = (base.join("other/json"), base.join("other/lock"));
            std::fs::write(&json, manifest).unwrap();
            let empty = LockFile { packages: vec![] }.to_pretty();
            std::fs::write(&lock, &empty).unwrap();
            let _ = std::fs::remove_file(root.join(link));
            symlink(to, root.join(link)).unwrap();
            let err = match verb {
                "install" => install(&root),
                "update" => update(&root),
                "add" => add(&root, "Acme/More", util()),
                _ => remove(&root, "Zed/Zed"),
            }
            .expect_err(&case);
            assert!(err.contains("leads out of the project"), "{case}: {err}");
            assert_eq!(std::fs::read_to_string(&json).unwrap(), manifest, "{case}");
            assert_eq!(std::fs::read_to_string(&lock).unwrap(), empty, "{case}");
            assert_eq!(std::fs::read_dir(base.join("other")).unwrap().count(), 2);
            let own = std::fs::read_to_string(root.join(MANIFEST_FILE)).unwrap();
            assert_eq!(own, manifest, "{case}");
            assert!(!root.join("vendor/Acme").exists(), "{case}: written first");
            let _ = std::fs::remove_file(root.join(link));
        }
        // The lock never takes the place of the manifest.
        std::fs::remove_file(root.join(LOCK_FILE)).ok();
        symlink(MANIFEST_FILE, root.join(LOCK_FILE)).unwrap();
        let err = update(&root).unwrap_err();
        assert!(err.contains("which it would replace"), "{err}");
        let own = std::fs::read_to_string(root.join(MANIFEST_FILE)).unwrap();
        assert_eq!(own, manifest);
        std::fs::remove_file(root.join(LOCK_FILE)).unwrap();
        // Reading through such a link is harmless, and a link inside the project is followed.
        std::fs::remove_file(root.join(MANIFEST_FILE)).ok();
        symlink("../other/json", root.join(MANIFEST_FILE)).unwrap();
        std::fs::write(root.join("real.lock"), "").unwrap();
        symlink("real.lock", root.join(LOCK_FILE)).unwrap();
        update(&root).unwrap();
        assert!(root.join(LOCK_FILE).is_symlink());
        assert!(LockFile::parse(&std::fs::read_to_string(root.join("real.lock")).unwrap()).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn install_add_remove_flow_with_path_deps() {
        let root = tmp("app");
        std::fs::create_dir_all(&root).unwrap();
        // a local package to depend on
        let libdir = root.join("libs/Util");
        std::fs::create_dir_all(&libdir).unwrap();
        std::fs::write(libdir.join("mod.phg"), b"package Acme.Util;").unwrap();
        // app manifest requiring it by path
        std::fs::write(
            root.join(MANIFEST_FILE),
            r#"{"name":"Acme/App","require":{"Acme/Util":{"path":"libs/Util"}}}"#,
        )
        .unwrap();

        let rep = install(&root).unwrap();
        assert_eq!(rep.installed, vec!["Acme/Util path".to_string()]);
        assert!(root.join("vendor/Acme/Util/mod.phg").exists());
        assert!(root.join(LOCK_FILE).exists());
        // offline verify passes on a fresh install
        verify_locked(&root).unwrap();

        // add a second path dep via the API
        std::fs::create_dir_all(root.join("libs/Extra")).unwrap();
        std::fs::write(root.join("libs/Extra/mod.phg"), b"package Acme.Extra;").unwrap();
        add(&root, "Acme/Extra", SourceSpec::Path("libs/Extra".into())).unwrap();
        assert!(root.join("vendor/Acme/Extra/mod.phg").exists());
        let manifest = std::fs::read_to_string(root.join(MANIFEST_FILE)).unwrap();
        assert!(manifest.contains("Acme/Extra"));

        // remove it
        remove(&root, "Acme/Extra").unwrap();
        assert!(!root.join("vendor/Acme/Extra").exists());
        assert!(!std::fs::read_to_string(root.join(MANIFEST_FILE))
            .unwrap()
            .contains("Acme/Extra"));

        // removing a non-dependency errors
        assert!(remove(&root, "No/Such").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn add_and_remove_keep_the_keys_they_do_not_know() {
        let root = tmp("keys");
        std::fs::create_dir_all(root.join("libs/Util")).unwrap();
        std::fs::write(root.join("libs/Util/mod.phg"), b"package Acme.Util;").unwrap();
        let text = r#"{"name":"Acme/App","serve":{"port":8080},"require":{},"x-tool":[1]}"#;
        std::fs::write(root.join(MANIFEST_FILE), text).unwrap();
        let on_disk =
            || Json::parse(&std::fs::read_to_string(root.join(MANIFEST_FILE)).unwrap()).unwrap();
        add(&root, "Acme/Util", SourceSpec::Path("libs/Util".into())).unwrap();
        let doc = on_disk();
        assert_eq!(doc.get("serve"), Json::parse(text).unwrap().get("serve"));
        assert!(doc.get("x-tool").is_some());
        remove(&root, "Acme/Util").unwrap();
        assert_eq!(on_disk(), Json::parse(text).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn add_never_writes_over_a_manifest_it_cannot_read() {
        let root = tmp("unreadable");
        std::fs::create_dir_all(&root).unwrap();
        // Not UTF-8: the read fails, and the file must still hold these bytes afterwards.
        let bytes = b"{\"name\":\"Acme/App\",\"note\":\"\xff\"}";
        std::fs::write(root.join(MANIFEST_FILE), bytes).unwrap();
        let err = add(&root, "Acme/Util", SourceSpec::Path("u".into())).unwrap_err();
        assert!(err.contains("cannot read phorj.json"), "{err}");
        assert_eq!(std::fs::read(root.join(MANIFEST_FILE)).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_refuses_an_unreadable_lock_and_update_rewrites_it() {
        let root = tmp("badlock");
        std::fs::create_dir_all(root.join("libs/Util")).unwrap();
        std::fs::write(root.join("libs/Util/mod.phg"), b"package Acme.Util;").unwrap();
        std::fs::write(
            root.join(MANIFEST_FILE),
            r#"{"name":"Acme/App","require":{"Acme/Util":{"path":"libs/Util"}}}"#,
        )
        .unwrap();
        std::fs::write(root.join(LOCK_FILE), "not a lock").unwrap();
        let err = install(&root).unwrap_err();
        assert!(
            err.contains("phorj.lock") && err.contains("phg update"),
            "{err}"
        );
        update(&root).unwrap();
        let lock = std::fs::read_to_string(root.join(LOCK_FILE)).unwrap();
        assert!(LockFile::parse(&lock).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_without_manifest_errors() {
        let root = tmp("empty");
        std::fs::create_dir_all(&root).unwrap();
        assert!(install(&root).unwrap_err().contains("no phorj.json"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
