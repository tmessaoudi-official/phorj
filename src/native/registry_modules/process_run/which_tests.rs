//! `which_in` against an explicit PATH: no env mutation, so these run beside every other test.
//! The three-leg cases (the PHP helper included) are `tests/process_which.rs`.

use super::which_in;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// A fresh directory under the system temp dir, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("phorj-which-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }
    fn dir(&self, name: &str) -> PathBuf {
        let d = self.0.join(name);
        fs::create_dir_all(&d).unwrap();
        d
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn file(dir: &Path, name: &str, mode: u32) -> String {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    fs::write(&p, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
    p.to_str().unwrap().to_owned()
}

fn path_of(dirs: &[&str]) -> String {
    dirs.join(":")
}

#[cfg(unix)]
#[test]
fn the_first_runnable_regular_file_wins() {
    let s = Scratch::new("first");
    let (a, b, c) = (s.dir("a"), s.dir("b"), s.dir("c"));
    // `a` holds a file with no execute bit, `b` a directory named like the tool: both are skipped.
    file(&a, "tool", 0o644);
    fs::create_dir_all(b.join("tool")).unwrap();
    let want = file(&c, "tool", 0o755);
    let d = s.dir("d");
    file(&d, "tool", 0o755);
    let p = path_of(&[
        a.to_str().unwrap(),
        b.to_str().unwrap(),
        c.to_str().unwrap(),
        d.to_str().unwrap(),
    ]);
    assert_eq!(which_in("tool", Some(OsStr::new(&p))), Some(want));
}

#[cfg(unix)]
#[test]
fn any_execute_bit_counts_the_mode_not_the_caller() {
    let s = Scratch::new("bits");
    for (i, mode) in [0o100, 0o010, 0o001].into_iter().enumerate() {
        let d = s.dir(&format!("m{i}"));
        let want = file(&d, "tool", mode);
        assert_eq!(
            which_in("tool", Some(d.as_os_str())),
            Some(want),
            "mode {mode:o}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_is_followed_and_returned_as_found() {
    let s = Scratch::new("link");
    let (real, bin) = (s.dir("real"), s.dir("bin"));
    let target = file(&real, "tool", 0o755);
    std::os::unix::fs::symlink(&target, bin.join("tool")).unwrap();
    std::os::unix::fs::symlink(real.join("gone"), bin.join("dangling")).unwrap();
    let p = bin.to_str().unwrap().to_owned();
    assert_eq!(
        which_in("tool", Some(OsStr::new(&p))),
        Some(format!("{p}/tool"))
    );
    assert_eq!(which_in("dangling", Some(OsStr::new(&p))), None);
}

#[cfg(unix)]
#[test]
fn relative_and_empty_entries_are_skipped() {
    let s = Scratch::new("rel");
    let d = s.dir("d");
    file(&d, "tool", 0o755);
    // The working directory of the test runner is the crate root, which has no `tool`; a relative
    // entry naming the scratch dir must still be skipped rather than resolved.
    let rel = format!("{}", d.strip_prefix("/").unwrap().display());
    for p in ["", ".", "::", &rel] {
        assert_eq!(which_in("tool", Some(OsStr::new(p))), None, "PATH={p:?}");
    }
}

#[cfg(unix)]
#[test]
fn trailing_slashes_are_trimmed_and_nothing_else_is_normalised() {
    let s = Scratch::new("slash");
    let d = s.dir("d");
    file(&d, "tool", 0o755);
    let base = d.to_str().unwrap();
    for p in [
        format!("{base}/"),
        format!("{base}//"),
        format!("{base}///"),
    ] {
        assert_eq!(
            which_in("tool", Some(OsStr::new(&p))),
            Some(format!("{base}/tool")),
            "{p}"
        );
    }
}

#[test]
fn a_name_that_is_not_a_command_name_is_null() {
    let p = OsStr::new("/usr/bin:/bin");
    for name in ["", "a/b", "/bin/sh", "./sh", "s\0h"] {
        assert_eq!(which_in(name, Some(p)), None, "{name:?}");
    }
    // `.` and `..` resolve to directories under any PATH entry, never to a regular file.
    assert_eq!(which_in(".", Some(p)), None);
    assert_eq!(which_in("..", Some(p)), None);
}

#[test]
fn an_unset_path_is_null() {
    assert_eq!(which_in("sh", None), None);
}

#[cfg(unix)]
#[test]
fn a_name_with_a_slash_is_not_looked_up_even_where_it_would_resolve() {
    let s = Scratch::new("slashname");
    let d = s.dir("d");
    let sub = d.join("sub");
    fs::create_dir_all(&sub).unwrap();
    file(&sub, "x", 0o755);
    assert_eq!(which_in("sub/x", Some(d.as_os_str())), None);
}

/// A FIFO with every execute bit is not a regular file: only `is_file` keeps it out.
#[cfg(unix)]
#[test]
fn a_special_file_with_execute_bits_is_not_runnable() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("fifo");
    let d = s.dir("d");
    let fifo = d.join("tool");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    fs::set_permissions(&fifo, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(which_in("tool", Some(d.as_os_str())), None);
}
