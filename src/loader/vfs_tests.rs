//! Tests of the loader's disk seam (DEC-746 (1a)).

use super::*;

/// A replay path names its archive key by components, so `.`, `..` and a doubled separator agree;
/// an absolute path or one outside the replay root names no packed file.
#[test]
fn a_replay_path_keys_by_its_components() {
    assert_eq!(
        key(Path::new("app/src/x.phg")).as_deref(),
        Some("src/x.phg")
    );
    assert_eq!(
        key(Path::new("./app//src/../src/x.phg")).as_deref(),
        Some("src/x.phg")
    );
    assert_eq!(key(Path::new("app")).as_deref(), Some(""));
    assert_eq!(key(Path::new("/app/src/x.phg")), None);
    assert_eq!(key(Path::new("src/x.phg")), None);
    assert_eq!(key(Path::new("app/../..")), None);
    assert_eq!(replay_path("src/x.phg"), PathBuf::from("app/src/x.phg"));
    assert_eq!(replay_path(""), PathBuf::from("app"));
}

/// Every disk question the loader asks goes through this file: a built binary must never read the
/// machine it runs on for its program (`tests/build_project.rs` proves it end to end; this keeps a
/// new call from going around the seam).
#[test]
fn the_loader_asks_the_disk_only_through_the_seam() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/loader");
    let mut offenders = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("src/loader")
        .map(|e| e.expect("entry").path())
        .collect();
    files.sort();
    assert!(files.len() > 10, "found only {} loader files", files.len());
    for f in files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if name == "vfs.rs" || name.ends_with("tests.rs") || f.is_dir() {
            continue;
        }
        let text = std::fs::read_to_string(&f).expect("read");
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        for call in [
            "std::fs::",
            ".is_dir()",
            ".is_file()",
            ".canonicalize()",
            "read_dir",
            ".exists()",
            "metadata(",
        ] {
            if code.contains(call) {
                offenders.push(format!("{name}: {call}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "disk calls outside loader::vfs: {offenders:?}"
    );
}
