//! A package's links are copied as links and hashed by their target text, never followed (DEC-784).
use super::*;
use std::os::unix::fs::symlink;
use std::sync::mpsc;
use std::time::Duration;

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("phorj_pm_link_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// Runs `f` on its own thread and fails the test if it has not returned within 20 s.
fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("did not finish: a link was followed")
}

#[test]
fn copy_tree_copies_a_link_as_a_link() {
    let src = tmp("copy_src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("a.phg"), b"x").unwrap();
    symlink("..", src.join("sub/up")).unwrap();
    let outside = tmp("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret"), b"not part of the package").unwrap();
    symlink(outside.join("secret"), src.join("out")).unwrap();
    let dst = tmp("copy_dst");
    let (s, d) = (src.clone(), dst.clone());
    bounded(move || copy_tree(&s, &d)).unwrap();
    let up = std::fs::symlink_metadata(dst.join("sub/up")).unwrap();
    assert!(up.file_type().is_symlink());
    assert_eq!(
        std::fs::read_link(dst.join("sub/up")).unwrap(),
        PathBuf::from("..")
    );
    let out = std::fs::symlink_metadata(dst.join("out")).unwrap();
    assert!(
        out.file_type().is_symlink(),
        "the outside file was copied in"
    );
    assert_eq!(std::fs::read(dst.join("a.phg")).unwrap(), b"x");
    for p in [&src, &dst, &outside] {
        let _ = std::fs::remove_dir_all(p);
    }
}

#[test]
fn tree_hash_hashes_a_link_by_its_target() {
    let dir = tmp("hash");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.phg"), b"x").unwrap();
    symlink(".", dir.join("loop")).unwrap();
    let d = dir.clone();
    let h1 = bounded(move || tree_hash(&d)).unwrap();
    std::fs::remove_file(dir.join("loop")).unwrap();
    symlink("..", dir.join("loop")).unwrap();
    let d = dir.clone();
    let h2 = bounded(move || tree_hash(&d)).unwrap();
    assert_ne!(h1, h2, "a changed link target must change the hash");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tree_hash_without_links_is_unchanged() {
    // Pinned on the code before DEC-784, so existing `phorj.lock` pins still verify.
    let dir = tmp("pin");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.phg"), b"package Acme.Util;").unwrap();
    std::fs::write(dir.join("sub/b.phg"), b"x").unwrap();
    let h = tree_hash(&dir).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(h, PINNED);
}

const PINNED: &str = "6766ea3f019c746d762070855929b7beb69a7f4656b736fc3ff8b046019ee29e";
