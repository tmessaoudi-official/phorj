//! The failure branches of the durable copies that a program cannot provoke through the folder seam:
//! a folder fsync that fails after the rename (NotSynced, DEC-712) and a copy whose source read fails
//! part-way (the abandon path: `copyNew` drops its reservation, no temp is left). The PHP twin's
//! NotSynced branch is not reached by any test; its abandon path is (the same `/proc/self/mem` read).

use super::*;
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phorj-fcd-unit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn failing_sync(_: &Path) -> Io<()> {
    Err(std::io::Error::other("injected folder fsync failure"))
}

fn entries(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn a_failed_folder_fsync_after_the_rename_is_not_synced_and_the_copy_is_in_place() {
    let d = dir("notsynced");
    let src = d.join("src");
    std::fs::write(&src, "bytes").unwrap();
    let (from, old, new) = (src.to_str().unwrap(), d.join("old"), d.join("new"));
    std::fs::write(&old, "old").unwrap();
    for (op, to, replace, done) in [
        ("copyAtomic", &old, true, "replaced"),
        ("copyNew", &new, false, "created"),
    ] {
        let err =
            copy_durable_with(op, from, to.to_str().unwrap(), replace, &failing_sync).unwrap_err();
        assert!(
            err.starts_with("<<NotSynced:injected folder fsync failure>>"),
            "{op} marker: {err}"
        );
        assert!(err.contains(done), "{op} says it {done} the file: {err}");
        assert_eq!(
            std::fs::read_to_string(to).unwrap(),
            "bytes",
            "{op} copy is in place"
        );
    }
    assert_eq!(entries(&d), ["new", "old", "src"], "no temp left");
    let _ = std::fs::remove_dir_all(&d);
}

/// `/proc/self/mem` is a regular file whose read at offset 0 fails (EIO): the copy fails after the
/// reservation and the temp exist, so both must be removed.
#[cfg(target_os = "linux")]
#[test]
fn a_copy_whose_source_read_fails_leaves_nothing_behind() {
    let d = dir("abandon");
    let keep = d.join("kept");
    std::fs::write(&keep, "kept").unwrap();
    for (op, name, replace) in [("copyNew", "new", false), ("copyAtomic", "kept", true)] {
        let to = d.join(name);
        let err = copy_durable_with(op, "/proc/self/mem", to.to_str().unwrap(), replace, &|_| {
            Ok(())
        })
        .unwrap_err();
        assert!(
            err.starts_with("<<FileSystemIoError:Input/output error>>"),
            "{op} marker: {err}"
        );
        assert_eq!(
            entries(&d),
            ["kept"],
            "{op}: no reservation and no temp left"
        );
    }
    assert_eq!(
        std::fs::read_to_string(&keep).unwrap(),
        "kept",
        "copyAtomic changed nothing"
    );
    let _ = std::fs::remove_dir_all(&d);
}
