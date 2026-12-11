//! DEC-658 — `Process.which(name): string?` on all three legs (VM, tree-walker, transpiled PHP),
//! under a PATH and a working directory this test builds.
//!
//! `Core.Process` is impure, so the differential quarantines it and the PHP helper
//! `__phorj_proc_which` would otherwise run in no gate. Each leg is a CHILD process with its own
//! PATH, so nothing here mutates the test runner's environment.
//!
//! This box runs as root, where PHP's `is_executable` and the mode bits agree on every file; the
//! helper reads the mode bits so the legs agree for any user, and the `0o010` case below is the one
//! a non-root runner would catch if either leg asked the caller's access instead.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// The PHP oracle as an ABSOLUTE path (`PHORJ_PHP`, else `php` on this process's PATH), or `None`
/// to skip the PHP leg: `PHORJ_SKIP_PHP=1` (the pre-commit fast tier), or no PHP, which fails
/// instead under `PHORJ_REQUIRE_PHP=1`. Absolute because every leg here runs with the test's own
/// PATH, and `Command` looks a bare program name up on the CHILD's PATH once one is set.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let abs = Command::new(&cand)
        .args(["-n", "-r", "echo PHP_BINARY;"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .filter(|p| p.starts_with('/'));
    if abs.is_none() {
        eprintln!(
            "SKIP process which php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it"
        );
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
    }
    abs
}

/// A scratch tree, removed on drop.
struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tool(dir: &Path, name: &str, mode: u32) {
    fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    fs::write(&p, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
}

/// The program: one `which` per name, printed as the path relative to `root` (so the expected
/// text does not depend on where the temp dir is) or `null`. A name is the CONTENT of a phorj
/// string literal; its label prints `\u{0}` as `<nul>`.
fn program(names: &[&str]) -> String {
    let calls: String = names
        .iter()
        .map(|n| {
            let label = n.replace("\\u{0}", "<nul>");
            format!(
                "    Output.printLine(\"{label}=\" + (Process.which(\"{n}\") ?? \"null\").replace(root, \"<root>\"));\n"
            )
        })
        .collect();
    format!(
        "package Main;\nimport Core.Output;\nimport Core.String;\nimport Core.Process;\nimport Core.Environment;\n\
         import Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
         string root = Environment.get(\"WHICH_ROOT\") ?? \"?\";\n{calls}}}\n"
    )
}

/// Run one leg: `argv` with PATH, WHICH_ROOT and the working directory set, stdout returned.
fn leg(argv: &[&str], path: impl AsRef<OsStr>, root: &Path, cwd: &Path) -> String {
    let out = Command::new(argv[0])
        .args(&argv[1..])
        .env_clear()
        .env("WHICH_ROOT", root)
        .env("PATH", path)
        .current_dir(cwd)
        .output()
        .expect("leg runs");
    assert!(
        out.status.success(),
        "{argv:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn which_agrees_on_every_leg() {
    let root = std::env::temp_dir().join(format!("phorj-which-legs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let t = Tree(root.clone());
    let (a, b, c, d) = (t.0.join("a"), t.0.join("b"), t.0.join("c"), t.0.join("d"));
    tool(&a, "tool", 0o644); // no execute bit: skipped
    fs::create_dir_all(b.join("tool")).unwrap(); // a directory: skipped
    tool(&c, "tool", 0o755); // the first runnable file: found
    tool(&d, "tool", 0o755); // shadowed by c
    tool(&d, "grouponly", 0o010); // another user's bit only: still found (the mode bits)
    std::os::unix::fs::symlink(c.join("tool"), d.join("linked")).unwrap();
    std::os::unix::fs::symlink(c.join("gone"), d.join("dangling")).unwrap();
    // `sub/x` exists under `d`: only the not-a-command-name rule keeps `sub/x` from resolving.
    tool(&d.join("sub"), "x", 0o755);
    // The working directory holds a runnable `cwdonly`: the empty and `.` entries must not find it.
    let cwd = t.0.join("cwd");
    tool(&cwd, "cwdonly", 0o755);
    // An entry that is not UTF-8 holds the only `rawonly`: it is skipped, because a phorj `string`
    // cannot hold the path it would give.
    let raw = t.0.join(OsStr::from_bytes(b"r\xffw"));
    tool(&raw, "rawonly", 0o755);
    let s = |p: &Path| p.to_str().unwrap().to_owned();
    let mut path = OsString::from("::.:");
    path.push(raw.as_os_str());
    path.push(format!(
        ":{}:{}:{}///:{}:/phorj-no-such-dir",
        s(&a),
        s(&b),
        s(&c),
        s(&d)
    ));

    let names = [
        "tool",
        "grouponly",
        "linked",
        "dangling",
        "cwdonly",
        "missing",
        "sub/x",
        ".",
        "..",
        "rawonly",
        // NUL: PHP 8.6's `is_file` throws on it and 8.5's returns false; both legs answer null.
        "s\\u{0}h",
    ];
    let src = program(&names);
    let file = t.0.join("prog.phg");
    fs::write(&file, &src).unwrap();
    let f = s(&file);
    let want = "tool=<root>/c/tool\ngrouponly=<root>/d/grouponly\nlinked=<root>/d/linked\n\
                dangling=null\ncwdonly=null\nmissing=null\nsub/x=null\n.=null\n..=null\n\
                rawonly=null\ns<nul>h=null\n";

    assert_eq!(leg(&[BIN, "run", &f], &path, &t.0, &cwd), want, "vm");
    assert_eq!(
        leg(&[BIN, "run", "--no-jit", &f], &path, &t.0, &cwd),
        want,
        "vm --no-jit"
    );
    assert_eq!(
        leg(&[BIN, "run", "--tree-walker", &f], &path, &t.0, &cwd),
        want,
        "tree-walker"
    );

    let php_file = t.0.join("prog.php");
    let code = phorj::cli::cmd_transpile(&src).expect("transpiles");
    // The DEFINITION, not the call site: the pre-commit tier skips PHP, and this is what still
    // catches a dropped gate there.
    assert!(
        code.contains("function __phorj_proc_which("),
        "the helper is emitted"
    );
    fs::write(&php_file, code).unwrap();
    if let Some(php) = php_bin() {
        let pf = s(&php_file);
        let got = leg(
            &[&php, "-n", "-d", "display_errors=stderr", &pf],
            &path,
            &t.0,
            &cwd,
        );
        assert_eq!(got, want, "php");
    }
}

#[test]
fn an_unset_path_finds_nothing_on_every_leg() {
    let root = std::env::temp_dir().join(format!("phorj-which-unset-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let t = Tree(root.clone());
    fs::create_dir_all(&t.0).unwrap();
    let src = program(&["sh"]);
    let file = t.0.join("prog.phg");
    fs::write(&file, &src).unwrap();
    let run = |argv: &[&str]| {
        let out = Command::new(argv[0])
            .args(&argv[1..])
            .env_clear()
            .env("WHICH_ROOT", &t.0)
            .current_dir(&t.0)
            .output()
            .expect("leg runs");
        assert!(
            out.status.success(),
            "{argv:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let f = file.to_str().unwrap();
    assert_eq!(run(&[BIN, "run", f]), "sh=null\n", "vm");
    assert_eq!(
        run(&[BIN, "run", "--tree-walker", f]),
        "sh=null\n",
        "tree-walker"
    );
    if let Some(php) = php_bin() {
        let php_file = t.0.join("prog.php");
        fs::write(
            &php_file,
            phorj::cli::cmd_transpile(&src).expect("transpiles"),
        )
        .unwrap();
        let pf = php_file.to_str().unwrap();
        assert_eq!(
            run(&[&php, "-n", "-d", "display_errors=stderr", pf]),
            "sh=null\n",
            "php"
        );
    }
}

/// A file made runnable between two lookups is found by the second. On the PHP leg that needs the
/// helper's `clearstatcache()`: PHP keeps the last `stat`, so without it the second lookup reads the
/// old mode. The mode changes from OUTSIDE (a background `chmod` two seconds after the start) and
/// the program polls with nothing but a sleep between lookups (every 100 ms, up to 20 s, printing
/// only whether it was seen, so a slow box changes the wait, not the output): a `Process.run` in
/// between would hide the missing call, because the PHP helper's `stream_get_contents` on a pipe
/// replaces that one-entry cache (probed 2026-12-10). PATH is the one directory, so the last path
/// PHP stat'ed is always `late`.
#[test]
fn a_mode_change_between_two_lookups_is_seen_on_every_leg() {
    let root = std::env::temp_dir().join(format!("phorj-which-chmod-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let t = Tree(root.clone());
    let bin = t.0.join("bin");
    fs::create_dir_all(&bin).unwrap();
    // The background child's output goes to /dev/null, so `sh` returns at once on every leg.
    let src = "package Main;\nimport Core.Output;\nimport Core.Process;\nimport Core.Environment;\n\
               import Core.Time;\nimport Core.Time.Duration;\n\
               import Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
               string target = (Environment.get(\"WHICH_ROOT\") ?? \"?\") + \"/bin/late\";\n\
               discard Process.run(\"/bin/sh\", [\"-c\", \"(/bin/sleep 2; /bin/chmod 755 '\" + target + \"') >/dev/null 2>&1 &\"]);\n\
               Output.printLine(\"before={Process.which(\"late\") ?? \"null\"}\");\n\
               mutable bool seen = false;\n\
               mutable int polls = 0;\n\
               while (!seen && polls < 200) {\n\
               Time.sleep(Duration.milliseconds(100));\n\
               seen = (Process.which(\"late\") ?? \"null\") == target;\n\
               polls = polls + 1;\n\
               }\n\
               Output.printLine(\"after={seen}\");\n}\n";
    let file = t.0.join("prog.phg");
    fs::write(&file, src).unwrap();
    let php_file = t.0.join("prog.php");
    fs::write(
        &php_file,
        phorj::cli::cmd_transpile(src).expect("transpiles"),
    )
    .unwrap();
    let path = bin.to_str().unwrap().to_owned();
    let mut legs: Vec<Vec<String>> = vec![
        vec![BIN.into(), "run".into(), file.to_str().unwrap().into()],
        vec![
            BIN.into(),
            "run".into(),
            "--tree-walker".into(),
            file.to_str().unwrap().into(),
        ],
    ];
    if let Some(php) = php_bin() {
        legs.push(vec![php, "-n".into(), php_file.to_str().unwrap().into()]);
    }
    for argv in legs {
        tool(&bin, "late", 0o644); // reset before each leg
        let a: Vec<&str> = argv.iter().map(String::as_str).collect();
        assert_eq!(
            leg(&a, &path, &t.0, &t.0),
            "before=null\nafter=true\n",
            "{argv:?}"
        );
    }
}
