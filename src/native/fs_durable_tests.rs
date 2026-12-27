//! The failure branches of the durable verbs that cannot be provoked from a program: a folder fsync
//! that fails after the rename (DEC-712) and a write that fails part-way through an append (DEC-714).
//! Each test fails the step through the body's seam and checks both the marker and the file left
//! behind. The PHP twins' copies of these branches are not reached by any test.

use super::*;
use std::io::Error;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phorj-fsd-unit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn failing_sync(_: &Path) -> Io<()> {
    Err(Error::other("injected folder fsync failure"))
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
fn a_failed_folder_fsync_after_the_rename_is_not_synced_and_the_text_is_in_place() {
    let d = dir("notsynced");
    let p = d.join("a.json");
    std::fs::write(&p, "old").unwrap();
    let err = write_atomic_with(p.to_str().unwrap(), b"new", &failing_sync).unwrap_err();
    assert_eq!(
        err,
        format!(
            "<<NotSynced:injected folder fsync failure>>Core.FileSystemModule.writeAtomic: `{}`: replaced, but its folder fsync failed",
            p.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "new",
        "the new text is in place"
    );
    assert_eq!(entries(&d), ["a.json"], "no temp left");

    let q = d.join("b.json");
    let err = create_new_with(
        "createNew",
        q.to_str().unwrap(),
        b"made",
        None,
        &failing_sync,
    )
    .unwrap_err();
    assert!(
        err.starts_with("<<NotSynced:injected folder fsync failure>>")
            && err.ends_with("`: created, but its folder fsync failed"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&q).unwrap(), "made");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_write_failing_mid_append_cuts_the_file_back() {
    let d = dir("cutback");
    let p = d.join("log.jsonl");
    std::fs::write(&p, "a\n").unwrap();
    // Writes half the data, then fails: the torn half must not stay in the file.
    let mut half_then_fail = |f: &mut File, b: &[u8]| -> Io<()> {
        f.write_all(&b[..b.len() / 2])?;
        Err(Error::other("injected write failure"))
    };
    let err = append_durable_with(p.to_str().unwrap(), b"bbbb\n", &mut half_then_fail).unwrap_err();
    assert_eq!(
        err,
        format!(
            "<<FileSystemIoError:injected write failure>>Core.FileSystemModule.appendDurable: `{}`",
            p.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "a\n",
        "cut back to the old size"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn create_new_leaves_only_the_target_and_never_overwrites() {
    // The plain path, checked for what it leaves behind: only the target, never a temp or a second name.
    let d = dir("plain");
    let p = d.join("c.json");
    create_new_with("createNew", p.to_str().unwrap(), b"x", None, &sync_folder).unwrap();
    assert_eq!(entries(&d), ["c.json"]);
    let err =
        create_new_with("createNew", p.to_str().unwrap(), b"y", None, &sync_folder).unwrap_err();
    assert!(err.starts_with("<<AlreadyExists:File exists>>"), "{err}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "x",
        "never overwritten"
    );
    assert_eq!(entries(&d), ["c.json"], "a refused create leaves nothing");
    let _ = std::fs::remove_dir_all(&d);
}

/// WRITEATOMIC-TEMP-READABLE: the temp that will replace a private file must already be private when
/// its first byte is written. A mode set after the write leaves the new text readable in between, and
/// a handle another user opens then keeps reading it after the chmod (permissions are checked at
/// open time; the temp's name is predictable).
#[cfg(unix)]
#[test]
fn the_temp_has_its_final_mode_before_the_first_byte() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("temp-mode");
    let p = d.join("conf.toml");
    let mut seen = Vec::new();
    for want in [0o600, 0o644] {
        let mode = Some(std::fs::Permissions::from_mode(want));
        let tmp = temp_with(&d, "writeAtomic", p.to_str().unwrap(), mode, &mut |f| {
            seen.push(f.metadata()?.permissions().mode() & 0o777);
            f.write_all(b"token = secret\n")
        })
        .unwrap();
        let end = std::fs::metadata(&tmp).unwrap().permissions().mode() & 0o777;
        assert_eq!(end, want, "the temp ends with the mode it was given");
        let _ = std::fs::remove_file(&tmp);
    }
    assert_eq!(seen, [0o600, 0o644], "the mode at the first byte");
    let _ = std::fs::remove_dir_all(&d);
}
