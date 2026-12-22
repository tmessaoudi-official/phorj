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

/// A source listing enters each real directory once. A directory that links back to an ancestor,
/// or several links to one directory nested level after level, made the walk loop until the path
/// grew too long or never finish; the listing must end, in a bounded time, with each file once.
#[cfg(unix)]
#[test]
fn a_listing_enters_each_real_directory_once() {
    use std::os::unix::fs::symlink;
    let root = std::env::temp_dir().join(format!("phorj-walk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut d = root.clone();
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("main.phg"), "package Main;\n").unwrap();
    symlink(&root, d.join("up")).unwrap();
    for level in 0..20 {
        let next = d.join(format!("n{level}"));
        std::fs::create_dir(&next).unwrap();
        std::fs::write(next.join(format!("F{level}.phg")), "package Main;\n").unwrap();
        symlink(&next, d.join(format!("a{level}"))).unwrap();
        symlink(&next, d.join(format!("b{level}"))).unwrap();
        d = next;
    }
    let dir = root.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(listing(Listing::Sources, &dir).map(|v| v.len()));
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(20));
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        got.expect("the listing did not finish within 20 s"),
        Ok(21),
        "each of the 21 files once"
    );
}
