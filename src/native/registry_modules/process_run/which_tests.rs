//! `which_in` against an explicit PATH: no env mutation, so these run beside every other test.
//! The three-leg cases (the PHP helper included) are `tests/process_which.rs`.

use super::{exts_of, lookup, which_in};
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

#[cfg(unix)]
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
    assert_eq!(which_in("tool", Some(OsStr::new(&p)), None), Some(want));
}

#[cfg(unix)]
#[test]
fn any_execute_bit_counts_the_mode_not_the_caller() {
    let s = Scratch::new("bits");
    for (i, mode) in [0o100, 0o010, 0o001].into_iter().enumerate() {
        let d = s.dir(&format!("m{i}"));
        let want = file(&d, "tool", mode);
        assert_eq!(
            which_in("tool", Some(d.as_os_str()), None),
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
        which_in("tool", Some(OsStr::new(&p)), None),
        Some(format!("{p}/tool"))
    );
    assert_eq!(which_in("dangling", Some(OsStr::new(&p)), None), None);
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
        assert_eq!(
            which_in("tool", Some(OsStr::new(p)), None),
            None,
            "PATH={p:?}"
        );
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
            which_in("tool", Some(OsStr::new(&p)), None),
            Some(format!("{base}/tool")),
            "{p}"
        );
    }
}

#[test]
fn a_name_that_is_not_a_command_name_is_null() {
    let p = OsStr::new("/usr/bin:/bin");
    for name in ["", "a/b", "/bin/sh", "./sh", "s\0h"] {
        assert_eq!(which_in(name, Some(p), None), None, "{name:?}");
    }
    // `.` and `..` resolve to directories under any PATH entry, never to a regular file.
    assert_eq!(which_in(".", Some(p), None), None);
    assert_eq!(which_in("..", Some(p), None), None);
}

#[test]
fn an_unset_path_is_null() {
    assert_eq!(which_in("sh", None, None), None);
}

#[cfg(unix)]
#[test]
fn a_name_with_a_slash_is_not_looked_up_even_where_it_would_resolve() {
    let s = Scratch::new("slashname");
    let d = s.dir("d");
    let sub = d.join("sub");
    fs::create_dir_all(&sub).unwrap();
    file(&sub, "x", 0o755);
    assert_eq!(which_in("sub/x", Some(d.as_os_str()), None), None);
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
    assert_eq!(which_in("tool", Some(d.as_os_str()), None), None);
}

/// DEC-681 (2a): the lookup core, run here on every platform with an explicit extension list and a
/// plain "regular file" test, so the order is pinned without a Windows host. Linux file systems
/// are case-sensitive, so each file is spelled exactly as its extension is listed.
fn plain(cand: &str) -> bool {
    Path::new(cand).is_file()
}

/// Returns the string the lookup builds (the entry, `/`, the name), not `dir.join(name)`, which is
/// backslashed off unix.
fn touch(dir: &Path, name: &str) -> String {
    fs::write(dir.join(name), "x").unwrap();
    format!("{}/{name}", dir.to_str().unwrap().trim_end_matches('/'))
}

fn joined(dirs: &[&Path]) -> std::ffi::OsString {
    std::env::join_paths(dirs).unwrap()
}

fn exts(list: &[&str]) -> Vec<String> {
    list.iter().map(|e| (*e).to_owned()).collect()
}

#[test]
fn the_exact_name_is_tried_before_any_extension() {
    let s = Scratch::new("exact");
    let d = s.dir("d");
    let want = touch(&d, "tool");
    touch(&d, "tool.exe");
    let p = joined(&[&d]);
    assert_eq!(
        lookup("tool", Some(&p), &exts(&[".com", ".exe"]), plain),
        Some(want)
    );
}

#[test]
fn extensions_are_tried_in_the_listed_order() {
    let s = Scratch::new("order");
    let d = s.dir("d");
    touch(&d, "tool.exe");
    let want = touch(&d, "tool.bat");
    let p = joined(&[&d]);
    assert_eq!(
        lookup("tool", Some(&p), &exts(&[".com", ".bat", ".exe"]), plain),
        Some(want)
    );
}

#[test]
fn every_extension_of_one_entry_is_tried_before_the_next_entry() {
    let s = Scratch::new("dirmajor");
    let (a, b) = (s.dir("a"), s.dir("b"));
    let want = touch(&a, "tool.exe");
    touch(&b, "tool");
    let p = joined(&[&a, &b]);
    assert_eq!(
        lookup("tool", Some(&p), &exts(&[".com", ".exe"]), plain),
        Some(want)
    );
}

#[test]
fn the_extension_is_appended_as_listed() {
    let s = Scratch::new("verbatim");
    let d = s.dir("d");
    // An entry with no leading dot is appended verbatim too: `tool` + `x` names `toolx`.
    let want = touch(&d, "toolx");
    let p = joined(&[&d]);
    assert_eq!(lookup("tool", Some(&p), &exts(&["x"]), plain), Some(want));
    assert_eq!(lookup("tool", Some(&p), &exts(&[]), plain), None);
}

#[test]
fn a_name_that_is_not_a_command_name_is_null_whatever_the_extensions() {
    let s = Scratch::new("badname");
    let d = s.dir("d");
    touch(&d, ".exe");
    let p = joined(&[&d]);
    for name in ["", "a/b", "s\0h"] {
        assert_eq!(
            lookup(name, Some(&p), &exts(&[".exe"]), plain),
            None,
            "{name:?}"
        );
    }
}

#[test]
fn pathext_splits_on_semicolons_and_drops_empty_entries() {
    assert_eq!(
        exts_of(Some(OsStr::new(".COM;.EXE;;.BAT;"))),
        exts(&[".COM", ".EXE", ".BAT"])
    );
    // Unset, empty or all-empty: no extension, so only the exact name is tried (DEC-741, PENDING).
    for v in [None, Some(OsStr::new("")), Some(OsStr::new(";;"))] {
        assert!(exts_of(v).is_empty(), "{v:?}");
    }
}

/// The real Windows path: `which_in` reads the extension list it is given, the file system decides,
/// and the answer spells the extension as `PATHEXT` does (`.EXE`), not as on disk (`tool.exe`):
/// the Windows file system matches either case.
#[cfg(not(unix))]
#[test]
fn off_unix_an_extension_finds_the_file() {
    let s = Scratch::new("win");
    let d = s.dir("d");
    fs::write(d.join("tool.exe"), "x").unwrap();
    let p = joined(&[&d]);
    let base = d.to_str().unwrap().trim_end_matches('/');
    assert_eq!(
        which_in("tool", Some(&p), Some(OsStr::new(".COM;.EXE"))),
        Some(format!("{base}/tool.EXE"))
    );
    assert_eq!(which_in("tool", Some(&p), None), None);
}

/// Through the native itself, against the runner's own PATH and PATHEXT: `cmd` is found as
/// `cmd.exe` (or `.EXE`, as PATHEXT spells it), which the exact-name lookup never did.
#[cfg(not(unix))]
#[test]
fn off_unix_the_native_finds_cmd() {
    use crate::value::Value;
    let got = super::n_which(&[Value::Str("cmd".into())], &mut String::new()).unwrap();
    match got {
        Value::Str(p) => assert!(p.to_lowercase().ends_with("cmd.exe"), "{p}"),
        other => panic!("cmd not found: {other:?}"),
    }
}
