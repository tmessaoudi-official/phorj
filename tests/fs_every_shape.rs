//! Every file verb on every kind of path (a file, a folder, a missing name, a link to each, a loop of links, a
//! file used as a folder, a closed folder, a last `/`, a name too long) gives one answer and leaves one tree on
//! the native leg and on PHP. PHP has no error codes, so its helpers read the reason from the system's words.
//! One program does all the cases, each in a folder of its own, so a stat PHP keeps too long shows here as well.
//! Under root the closed files are open: both legs then agree on that.
#![cfg(unix)]

use std::fs::{self, Permissions};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const PROGRAM: &str = include_str!("fixtures/fs_every_shape.phg");

const ONE: &str = "readText readBytes size exists listDir walk realPath linkInfo lines forEachLine writeText \
    writeBytes appendText writeAtomic createNew createNewMode appendDurable setMode createDir createDirMode \
    removeDir removeDirAll delete withLock tryWithLock lockForProcess File.read File.exists \
    File.size";
const TWO: &str = "copy move copyAtomic copyNew";
/// A failure of these ends the program, so each case has its own.
const ENDING_ONE: &str = "File.write File.append File.delete";
const ENDING_TWO: &str = "File.copy File.rename";
const SHAPES: &str =
    "f f/ f/x no no/x no/ e e/ d d/ d/. . lf ld ld/ ld/in dl dl/ dl/x dlx loop loop/x sf sd \
    sd/x rd rd/f rd/new long d/../f no/../f bin deep/a/b EMPTY lfs dls ./ f/. no/. d/./ d/.. d/../ d/sub/..";
const TARGETS: &str =
    "new f lf ld d e dl dlx loop sf sd/n rd/n rd/f no/x no/../new f/x long EMPTY \
    lfs dls f/ d/in/ f/. d/../ d/. no/. d/sub/..";

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP php leg: php not found — set PHORJ_REQUIRE_PHP=1 to require it");
    }
    ok.then_some(cand)
}

fn mode(p: &Path, bits: u32) {
    fs::set_permissions(p, Permissions::from_mode(bits)).unwrap();
}

/// The folder of one case.
fn build(at: &Path) {
    fs::create_dir_all(at.join("d/sub")).unwrap();
    for dir in ["e", "sd", "rd", "kept"] {
        fs::create_dir(at.join(dir)).unwrap();
    }
    for file in ["f", "d/in", "d/sub/deep", "sf", "sd/x", "rd/f", "kept/in"] {
        fs::write(at.join(file), "old\r\ntext\n").unwrap();
    }
    fs::write(at.join("bin"), b"\xff\xfe").unwrap();
    for (link, to) in [
        ("lf", "f"),
        ("ld", "d"),
        ("dl", "gone"),
        ("dlx", "nofolder/gone"),
        ("loop", "loop"),
        ("d/out", "../kept"),
        ("lfs", "f/"),
        ("dls", "gone/"),
    ] {
        symlink(to, at.join(link)).unwrap();
    }
    for (closed, bits) in [("sf", 0), ("sd", 0), ("rd", 0o555)] {
        mode(&at.join(closed), bits);
    }
}

/// What is under `at`, one line for each entry, with its mode and its text. Opens what is closed.
fn tree(root: &Path, at: &Path, out: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(at)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        let name = p.strip_prefix(root).unwrap().display().to_string();
        let meta = fs::symlink_metadata(&p).unwrap();
        if meta.is_symlink() {
            out.push(format!(
                "{name} -> {}",
                fs::read_link(&p).unwrap().display()
            ));
            continue;
        }
        let bits = meta.permissions().mode() & 0o7777;
        mode(&p, 0o700);
        if meta.is_dir() {
            out.push(format!("{name}/ {bits:o}"));
            tree(root, &p, out);
        } else {
            out.push(format!("{name} {bits:o} {:?}", fs::read(&p).unwrap()));
        }
    }
}

/// `verb path target`, one for each case.
fn cases(one: &'static str, two: &'static str) -> Vec<[&'static str; 3]> {
    let words = |s: &'static str| s.split_whitespace().collect::<Vec<_>>();
    let mut out = Vec::new();
    for v in words(one) {
        out.extend(words(SHAPES).into_iter().map(|p| [v, p, "new"]));
    }
    for v in words(two) {
        out.extend(words(SHAPES).into_iter().map(|p| [v, p, "new"]));
        for p in ["f", "d", "lf", "dl"] {
            out.extend(words(TARGETS).into_iter().map(|q| [v, p, q]));
        }
    }
    // It fails half way, at a closed folder: what is gone by then follows the disk's own order.
    out.retain(|c| c[0] != "removeDirAll" || !matches!(c[1], "." | "./"));
    out
}

/// The path of a shape in the folder of case `i`.
fn place(i: usize, shape: &str) -> String {
    match shape {
        "EMPTY" => String::new(),
        "long" => format!("c{i}/{}", "n".repeat(300)),
        _ => format!("c{i}/{shape}"),
    }
}

/// Runs every case with `leg` in a fresh `root`: the answers and the tree left.
fn run(leg: &mut Command, root: &Path, cases: &[[&str; 3]]) -> (Vec<String>, Vec<String>) {
    fs::create_dir_all(root).unwrap();
    for (i, [verb, path, target]) in cases.iter().enumerate() {
        build(&root.join(format!("c{i}")));
        leg.arg(verb).arg(place(i, path)).arg(place(i, target));
    }
    let out = leg.current_dir(root).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace(root.to_str().unwrap(), "ROOT");
    let answers: Vec<String> = text.split("\n--\n").map(str::to_string).collect();
    assert_eq!(
        (answers.len(), String::from_utf8_lossy(&out.stderr).as_ref()),
        (cases.len() + 1, ""),
        "{} {:?}",
        out.status,
        answers.last()
    );
    let mut left = Vec::new();
    tree(root, root, &mut left);
    (answers, left)
}

/// The program, transpiled when there is a PHP to run it, in a fresh folder.
fn programs(tag: &str) -> (PathBuf, PathBuf, Option<(String, PathBuf)>) {
    // `/tmp` may be a link, which `realPath` would show.
    let base = std::env::temp_dir().canonicalize().unwrap();
    let base = base.join(format!("phorj-fs-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let source = base.join("p.phg");
    fs::write(&source, PROGRAM).unwrap();
    let php = php_bin().map(|php| {
        let out = Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg("transpile")
            .arg(&source)
            .output()
            .unwrap();
        assert!(out.status.success());
        let program = base.join("p.php");
        fs::write(&program, out.stdout).unwrap();
        (php, program)
    });
    (base, source, php)
}

fn native(source: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_phg"));
    c.arg("run").arg(source).arg("--");
    c
}

fn php((bin, program): &(String, PathBuf), prepend: &str) -> Command {
    let mut c = Command::new(bin);
    c.args(["-d", "display_errors=1"]);
    c.args(["-d", &format!("auto_prepend_file={prepend}")]);
    c.arg(program);
    c
}

fn only(a: &[String], b: &[String]) -> Vec<String> {
    a.iter().filter(|l| !b.contains(l)).cloned().collect()
}

#[test]
fn every_verb_on_every_kind_of_path_is_the_same_on_php() {
    let (base, source, bridge) = programs("shapes");
    let cases = cases(ONE, TWO);
    let (native, native_tree) = run(&mut native(&source), &base.join("vm"), &cases);

    let answer = |want: [&str; 3]| &native[cases.iter().position(|c| *c == want).unwrap()];
    let left = |want: [&str; 3], entry: &str| {
        let at = cases.iter().position(|c| *c == want).unwrap();
        native_tree
            .iter()
            .any(|l| l.starts_with(&format!("c{at}/{entry} ")))
    };
    // A file copied onto itself keeps its text, by its name and through a link.
    for case in [["copy", "f", "f"], ["copy", "f", "lf"], ["copy", "lf", "f"]] {
        let at = cases.iter().position(|c| *c == case).unwrap();
        let f = native_tree
            .iter()
            .find(|l| l.starts_with(&format!("c{at}/f ")));
        assert!(
            f.is_some_and(|l| l.ends_with(&format!("{:?}", b"old\r\ntext\n"))),
            "{case:?}: {f:?}"
        );
    }
    // A link to a folder is removed itself, not what it leads to.
    assert_eq!(answer(["removeDirAll", "ld", "new"]), "ok");
    assert!(left(["removeDirAll", "ld", "new"], "d/in"));
    assert!(!left(["removeDirAll", "ld", "new"], "ld"));
    // So is one inside a folder that goes.
    assert!(!left(["removeDirAll", "d", "new"], "d/"));
    assert!(left(["removeDirAll", "d", "new"], "kept/in"));

    if let Some(bridge) = bridge {
        // Beside an application whose handler throws for every warning, the silenced ones too, and which
        // may speak another language (where the machine has it).
        let app = base.join("app.php");
        let before = "<?php setlocale(LC_ALL, 'fr_FR.UTF-8', 'de_DE.UTF-8'); \
                      set_error_handler(function ($n, $m) { throw new Error($m); });";
        fs::write(&app, before).unwrap();
        for (leg, prepend) in [("php", String::new()), ("app", app.display().to_string())] {
            let mut cmd = php(&bridge, &prepend);
            let (told, tree) = run(&mut cmd, &base.join(leg), &cases);
            let differ: Vec<String> = cases
                .iter()
                .zip(native.iter().zip(&told))
                .filter(|(_, (a, b))| a != b)
                .map(|(c, (a, b))| format!("{c:?}: native {a:?}, {leg} {b:?}"))
                .collect();
            assert!(differ.is_empty(), "{}", differ.join("\n"));
            assert_eq!(
                only(&native_tree, &tree),
                only(&tree, &native_tree),
                "{leg}"
            );
        }
    }
    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn a_file_verb_whose_failure_ends_the_program_is_the_same_on_php() {
    let (base, source, bridge) = programs("ending");
    let cases = cases(ENDING_ONE, ENDING_TWO);
    // What each case answers, or that it failed, and the tree it leaves.
    let all = |leg: &(dyn Fn() -> Command + Sync), root: PathBuf| -> Vec<(String, Vec<String>)> {
        let next = AtomicUsize::new(0);
        let done = Mutex::new(vec![(String::new(), Vec::new()); cases.len()]);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some([verb, path, target]) = cases.get(i) else {
                        break;
                    };
                    let at = root.join(format!("c{i}"));
                    build(&at);
                    let out = leg()
                        .args([verb, &*place(i, path), &*place(i, target)])
                        .current_dir(&root)
                        .output()
                        .unwrap();
                    let answer = match out.status.success() {
                        true => String::from_utf8(out.stdout).unwrap(),
                        false => "failed".to_string(),
                    };
                    let mut left = Vec::new();
                    tree(&at, &at, &mut left);
                    done.lock().unwrap()[i] = (answer, left);
                });
            }
        });
        done.into_inner().unwrap()
    };
    let told = all(&|| native(&source), base.join("vm"));
    let copied = |p, q| {
        &told[cases
            .iter()
            .position(|c| *c == ["File.copy", p, q])
            .unwrap()]
        .0
    };
    // The size, with the text kept (below: the tree is the one PHP leaves).
    assert_eq!(copied("f", "f"), "10\n--\n");
    assert_eq!(copied("f", "lf"), "10\n--\n");
    if let Some(bridge) = bridge {
        let there = all(&|| php(&bridge, ""), base.join("php"));
        let differ: Vec<String> = cases
            .iter()
            .zip(told.iter().zip(&there))
            .filter(|(_, (a, b))| a != b)
            .map(|(c, (a, b))| {
                format!(
                    "{c:?}: native {:?} {:?}, php {:?} {:?}",
                    a.0,
                    only(&a.1, &b.1),
                    b.0,
                    only(&b.1, &a.1)
                )
            })
            .collect();
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }
    fs::remove_dir_all(&base).unwrap();
}

/// The system does not move a file to another disk; PHP would copy it.
#[test]
fn a_move_to_another_disk_is_refused_on_every_leg() {
    use std::os::unix::fs::MetadataExt;
    let (base, source, bridge) = programs("disk");
    let other = Path::new("/dev/shm");
    let disk = |p: &Path| fs::metadata(p).map(|m| m.dev());
    if !other.is_dir() || disk(other).unwrap() == disk(&base).unwrap() {
        eprintln!("SKIP: /dev/shm is no other disk here");
        return;
    }
    let mut legs = vec![native(&source)];
    legs.extend(bridge.iter().map(|b| php(b, "")));
    for mut leg in legs {
        let (from, to) = (
            base.join("f"),
            other.join(format!("phorj-{}", std::process::id())),
        );
        fs::write(&from, "x").unwrap();
        let out = leg.arg("move").arg(&from).arg(&to).output().unwrap();
        let told = format!(
            "! Io Core.FileSystemModule.move: `{}`\nthe system: Invalid cross-device link\n--\n",
            from.display()
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), told, "{leg:?}");
        assert!(from.exists() && !to.exists());
    }
    fs::remove_dir_all(&base).unwrap();
}
