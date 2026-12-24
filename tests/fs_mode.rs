//! DEC-763 — permission bits: `FileSystem.setMode(path, mode)`, and the `mode` a folder or a file is
//! created with (`createDir`, `createNew`, `createNewBytes`). Each behaviour runs on the three legs —
//! the tree-walker, the VM and the transpiled PHP — in its own fresh folder. Unix only: on Windows there
//! are no permission bits to look at.
#![cfg(unix)]

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemNotFoundError;
import Core.FileSystemModule.FileSystemAlreadyExistsError;
import Core.FileSystemModule.FileSystemNotADirectoryError;
function say(string label, () => void throws FileSystemError act): void {
    try { act(); Output.printLine("{label}: done"); }
    catch (FileSystemNotFoundError e) { Output.printLine("{label}: not found"); }
    catch (FileSystemAlreadyExistsError e) { Output.printLine("{label}: already exists"); }
    catch (FileSystemError e) { Output.printLine("{label}: {e.message}"); }
}
"#;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-fsm-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = std::process::Command::new(&cand)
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

fn run_php(php: &str, src: &str, tag: &str) -> String {
    let dir = scratch(&format!("{tag}-phpsrc"));
    let file = dir.join("prog.php");
    std::fs::write(&file, cmd_transpile(src).expect("program transpiles")).unwrap();
    let out = std::process::Command::new(php)
        // PHP's own default, which a distribution's settings lift.
        .args(["-d", "memory_limit=128M"])
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Run `body` (`ROOT` = the leg's fresh folder) on every leg; assert its output, then `check(root)`.
fn every_leg(tag: &str, body: &str, expected: &str, check: impl Fn(&Path)) {
    let php = php_bin();
    for leg in ["tree", "vm", "php"] {
        let root = scratch(&format!("{tag}-{leg}"));
        let src = format!(
            "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{}\n}}\n",
            body.replace("ROOT", root.to_str().unwrap())
        );
        let got = match (leg, &php) {
            ("tree", _) => cmd_treewalk(&src).expect("runs on the tree-walker"),
            ("vm", _) => cmd_run(&src).expect("runs on the VM"),
            (_, Some(php)) => run_php(php, &src, tag),
            (_, None) => continue,
        };
        let root_text = root.to_str().unwrap();
        assert_eq!(got.replace(root_text, "ROOT"), expected, "{leg} leg output");
        check(&root);
        let _ = std::fs::remove_dir_all(&root);
    }
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o7777
}

#[test]
fn set_mode_changes_the_bits_link_info_reads() {
    every_leg(
        "set",
        r#"  try {
    FileSystem.createDir("ROOT/d");
    FileSystem.setMode("ROOT/d", 0o755);
    Output.printLine("mode before: {FileSystem.linkInfo("ROOT/d").mode}");
    FileSystem.setMode("ROOT/d", 0o700);
    Output.printLine("mode after: {FileSystem.linkInfo("ROOT/d").mode}");
  } catch (FileSystemError e) { Output.printLine("unexpected: {e.message}"); }
  say("missing", function(): void throws FileSystemError { FileSystem.setMode("ROOT/none", 0o700)?; });
  say("negative", function(): void throws FileSystemError { FileSystem.setMode("ROOT/d", -1)?; });
  say("too big", function(): void throws FileSystemError { FileSystem.setMode("ROOT/d", 0o10000)?; });"#,
        "mode before: 493\nmode after: 448\nmissing: not found\n\
         negative: Core.FileSystemModule.setMode: `ROOT/d`: mode -1 is not between 0 and 0o7777\n\
         too big: Core.FileSystemModule.setMode: `ROOT/d`: mode 4096 is not between 0 and 0o7777\n",
        |root| assert_eq!(mode(&root.join("d")), 0o700),
    );
}

#[test]
fn create_dir_gives_every_folder_it_makes_the_asked_bits() {
    every_leg(
        "dir",
        r#"  say("tree", function(): void throws FileSystemError { FileSystem.createDir("ROOT/a/b/c", mode: 0o700)?; });
  say("again", function(): void throws FileSystemError { FileSystem.createDir("ROOT/a/b/c", mode: 0o700)?; });
  // Within what was asked: a folder more closed than `mode` is fine.
  say("closed enough", function(): void throws FileSystemError { FileSystem.createDir("ROOT/a", mode: 0o755)?; });
  say("umask", function(): void throws FileSystemError { FileSystem.createDir("ROOT/open", mode: 0o777)?; });
  say("wider", function(): void throws FileSystemError { FileSystem.createDir("ROOT/open", mode: 0o700)?; });
  say("plain", function(): void throws FileSystemError { FileSystem.createDir("ROOT/open")?; });
  say("bad", function(): void throws FileSystemError { FileSystem.createDir("ROOT/x", mode: 0o10000)?; });"#,
        "tree: done\nagain: done\nclosed enough: done\numask: done\nwider: already exists\nplain: done\n\
         bad: Core.FileSystemModule.createDir: `ROOT/x`: mode 4096 is not between 0 and 0o7777\n",
        |root| {
            for d in ["a", "a/b", "a/b/c"] {
                assert_eq!(mode(&root.join(d)), 0o700, "{d}");
            }
            assert_eq!(mode(&root.join("open")), 0o777);
            assert!(!root.join("x").exists());
        },
    );
}

/// A folder that was not there at the first look and is there when it is made keeps its own bits, so it
/// is measured like one that was there all along (`new/..` is one such folder without a second process).
#[test]
fn create_dir_measures_a_folder_that_appears_meanwhile() {
    every_leg(
        "appears",
        r#"  try {
    FileSystem.createDir("ROOT/open");
    FileSystem.setMode("ROOT/open", 0o755);
    try { FileSystem.createDir("ROOT/open/new/..", mode: 0o700); Output.printLine("made"); }
    catch (FileSystemAlreadyExistsError e) { Output.printLine("refused"); }
    FileSystem.createDir("ROOT/open/other/..", mode: 0o755);
    FileSystem.createDir("ROOT/dot/a/.", mode: 0o700);
    FileSystem.createDir("ROOT/plain/a/.");
    Output.printLine("{FileSystem.isDir("ROOT/dot/a")} {FileSystem.isDir("ROOT/plain/a")}");
  } catch (FileSystemError e) { Output.printLine("unexpected: {e.message}"); }"#,
        "refused\ntrue true\n",
        |root| assert_eq!(mode(&root.join("dot/a")), 0o700),
    );
}

/// `a/..` makes `a`, an empty path makes nothing, and a file in the way is named, with and without `mode:`.
#[test]
fn create_dir_walks_the_path_as_written() {
    every_leg(
        "walk",
        r#"  for (string p in ["a/b/..", "c/../d", "e/./f//g/", "h/../."]) {
    say(p, function(): void throws FileSystemError { FileSystem.createDir("ROOT/plain/{p}")?; });
    say(p, function(): void throws FileSystemError { FileSystem.createDir("ROOT/mode/{p}", mode: 0o755)?; });
    try { Output.printLine("{FileSystem.isDir("ROOT/plain/{p}")} {FileSystem.isDir("ROOT/mode/{p}")}"); }
    catch (FileSystemError e) { Output.printLine("{e.message}"); }
  }
  say("empty", function(): void throws FileSystemError { FileSystem.createDir("")?; });
  say("empty mode", function(): void throws FileSystemError { FileSystem.createDir("", mode: 0o755)?; });
  say("file", function(): void throws FileSystemError { FileSystem.writeText("ROOT/file", "x")?; });
  mutable string long = "d";
  while (String.length(long) < 40000) { long = "{long}/{long}"; }
  for (bool bits in [false, true]) {
    try { if (bits) { FileSystem.createDir("ROOT/{long}", mode: 0o755); } else { FileSystem.createDir("ROOT/{long}"); } }
    catch (FileSystemError e) { Output.printLine("long: refused"); }
  }
  for (string p in ["file", "file/x", "file/x/y"]) {
    try { FileSystem.createDir("ROOT/{p}"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("exists"); }
    catch (FileSystemNotADirectoryError e) { Output.printLine("not a folder"); } catch (FileSystemError e) { Output.printLine("other"); }
  }"#,
        "a/b/..: done\na/b/..: done\ntrue true\nc/../d: done\nc/../d: done\ntrue true\n\
         e/./f//g/: done\ne/./f//g/: done\ntrue true\nh/../.: done\nh/../.: done\ntrue true\n\
         empty: Core.FileSystemModule.createDir: ``: the path is empty\n\
         empty mode: Core.FileSystemModule.createDir: ``: the path is empty\n\
         file: done\nlong: refused\nlong: refused\nexists\nnot a folder\nnot a folder\n",
        |root| {
            for d in ["a/b", "c", "d", "e/f/g", "h"] {
                assert!(root.join("plain").join(d).is_dir(), "{d}");
                assert!(root.join("mode").join(d).is_dir(), "{d}");
            }
        },
    );
}

/// Each way the system refuses has its own error, the same with and without `mode:`.
#[test]
fn create_dir_names_what_is_in_the_way() {
    let program = r#"  say("file", function(): void throws FileSystemError { FileSystem.writeText("ROOT/f", "x")?; });
  for (string p in ["ROOT/dangling/x", "ROOT/loop/x", "ROOT/f/", "ROOT/f/.", "ROOT/nn/../f/x", "/proc/zz", "/proc/zz/y"]) {
    for (bool bits in [false, true]) {
      try { if (bits) { FileSystem.createDir(p, mode: 0o755); } else { FileSystem.createDir(p); } Output.printLine("{p}: made"); }
      catch (FileSystemAlreadyExistsError e) { Output.printLine("{p}: exists"); }
      catch (FileSystemNotADirectoryError e) { Output.printLine("{p}: not a folder"); }
      catch (FileSystemNotFoundError e) { Output.printLine("{p}: not found"); }
      catch (FileSystemError e) { Output.printLine("{p}: other"); }
    }
  }"#;
    let php = php_bin();
    let mut answers = Vec::new();
    for leg in ["tree", "vm", "php"] {
        let root = scratch(&format!("way-{leg}"));
        let text = root.to_str().unwrap();
        std::os::unix::fs::symlink("nowhere", root.join("dangling")).unwrap();
        std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
        let src = format!(
            "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{}\n}}\n",
            program.replace("ROOT", text)
        );
        let got = match (leg, &php) {
            ("tree", _) => cmd_treewalk(&src).expect("runs on the tree-walker"),
            ("vm", _) => cmd_run(&src).expect("runs on the VM"),
            (_, Some(php)) => run_php(php, &src, "way"),
            (_, None) => continue,
        };
        answers.extend([got.replace(text, "ROOT")]);
        let _ = std::fs::remove_dir_all(&root);
    }
    for want in [
        "ROOT/f/: exists\nROOT/f/: exists\n",
        "ROOT/f/.: exists\nROOT/f/.: exists\n",
        "/proc/zz: not found\n",
    ] {
        assert!(answers[0].contains(want), "{want}: {}", answers[0]);
    }
    for got in &answers[1..] {
        assert_eq!(got, &answers[0]);
    }
}

/// Where PHP hides the root (`open_basedir`) the walk up the path still ends.
#[test]
fn create_dir_ends_where_php_hides_the_root() {
    let Some(php) = php_bin() else { return };
    let root = scratch("basedir");
    let src = format!(
        "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{
  say(\"plain\", function(): void throws FileSystemError {{ FileSystem.createDir(\"/srv/none/app\")?; }});
  say(\"mode\", function(): void throws FileSystemError {{ FileSystem.createDir(\"/srv/none/app\", mode: 0o755)?; }});
}}\n"
    );
    let file = root.join("prog.php");
    std::fs::write(&file, cmd_transpile(&src).expect("program transpiles")).unwrap();
    let out = std::process::Command::new(php)
        .args(["-d", "display_errors=0", "-d", "max_execution_time=5", "-d"])
        .arg(format!("open_basedir={}", root.display()))
        .arg(&file)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let _ = std::fs::remove_dir_all(&root);
    let refused = "Core.FileSystemModule.createDir: `/srv/none/app`";
    assert_eq!(text, format!("plain: {refused}\nmode: {refused}\n"));
}

#[test]
fn create_new_gives_the_file_the_asked_bits() {
    every_leg(
        "file",
        r#"  say("text", function(): void throws FileSystemError { FileSystem.createNew("ROOT/t", "secret", mode: 0o600)?; });
  say("bytes", function(): void throws FileSystemError { FileSystem.createNewBytes("ROOT/b", b"\x00", mode: 0o666)?; });
  say("default", function(): void throws FileSystemError { FileSystem.createNew("ROOT/n", "x")?; });
  say("twice", function(): void throws FileSystemError { FileSystem.createNew("ROOT/t", "other", mode: 0o600)?; });
  say("bad", function(): void throws FileSystemError { FileSystem.createNew("ROOT/z", "x", mode: -1)?; });"#,
        "text: done\nbytes: done\ndefault: done\ntwice: already exists\n\
         bad: Core.FileSystemModule.createNew: `ROOT/z`: mode -1 is not between 0 and 0o7777\n",
        |root| {
            assert_eq!(mode(&root.join("t")), 0o600);
            // Exactly what was asked, whatever the umask.
            assert_eq!(mode(&root.join("b")), 0o666);
            assert_eq!(std::fs::read(root.join("t")).unwrap(), b"secret");
            // Nothing left behind: no temp file, no half-made `z`.
            let mut names: Vec<_> = std::fs::read_dir(root)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            assert_eq!(names, ["b", "n", "t"]);
        },
    );
}

/// An application's error handler, or the words of another language, change no answer of `createDir`.
#[test]
fn create_dir_answers_the_same_beside_an_error_handler() {
    let Some(php) = php_bin() else { return };
    let handler = "set_error_handler(function ($n, $m) { if (error_reporting() & $n) { throw new Error($m); } });";
    let words = (
        "substr(error_get_last()['message'] ?? '', 9)",
        "'autre chose'",
    );
    for (before, (from, to)) in [("", ("", "")), (handler, ("", "")), ("", words)] {
        let root = scratch("handler");
        std::fs::write(root.join("file"), "").unwrap();
        let body = r#"  for (string p in ["a/b/c", "file", "file/x/y", "/proc/zz/y"]) {
    string whole = if (p == "/proc/zz/y") { p } else { "ROOT/{p}" };
    for (bool bits in [false, true]) {
      try { if (bits) { FileSystem.createDir(whole, mode: 0o755); } else { FileSystem.createDir(whole); } Output.printLine("{p}: done"); }
      catch (FileSystemAlreadyExistsError e) { Output.printLine("{p}: exists"); }
      catch (FileSystemNotADirectoryError e) { Output.printLine("{p}: not a folder"); }
      catch (FileSystemError e) { say(p, function(): void throws FileSystemError { throw e; }); }
    }
  }"#;
        let body = body.replace("ROOT", root.to_str().unwrap());
        let src =
            format!("{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n");
        let emitted = cmd_transpile(&src).expect("program transpiles");
        let file = root.join("prog.php");
        std::fs::write(root.join("before.php"), format!("<?php {before}")).unwrap();
        assert!(emitted.contains(from));
        std::fs::write(&file, emitted.replacen(from, to, 1)).unwrap();
        let prepend = format!("auto_prepend_file={}", root.join("before.php").display());
        let out = std::process::Command::new(&php)
            .args(["-d", &prepend])
            .arg(&file)
            .output();
        let got = String::from_utf8_lossy(&out.unwrap().stdout).into_owned();
        let native = cmd_run(&src).expect("runs on the VM");
        assert!(
            got.starts_with("a/b/c: done\na/b/c: done\nfile: exists\n"),
            "{got}"
        );
        match to {
            "" => assert_eq!(got, native, "with {before:?}"),
            // Under `/proc` only the words say why: all but that answer is the same.
            _ => assert!(
                got.starts_with(&native[..native.find("/proc").unwrap()]),
                "{got}"
            ),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
