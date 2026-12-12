//! R3 (DEC-652, DEC-711..718) — the durable file verbs of `Core.FileSystemModule`:
//! `writeAtomic`, `createNew`, `createNewBytes`, `appendDurable`, `linkInfo` and `lockForProcess`.
//!
//! Every behaviour runs on the three legs — the tree-walker, the VM and the transpiled PHP — each in
//! its OWN fresh folder: `lockForProcess` is never released before exit, so a path the test process
//! locked once would refuse every later leg (the PHP child included).
//!
//! What the integration tests cannot reach is unit-tested through the bodies' seams in
//! `src/native/fs_durable_tests.rs`: a folder fsync that fails after the rename (DEC-712) and a write
//! that fails mid-append (DEC-714). Those two branches of the PHP twins are NOT certified by execution.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::path::{Path, PathBuf};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Bytes;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.LinkInfo;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemNotFoundError;
import Core.FileSystemModule.FileSystemAlreadyExistsError;
import Core.FileSystemModule.FileSystemIsADirectoryError;
import Core.FileSystemModule.FileSystemNotSyncedError;
"#;

/// `phg run` (unlike the in-process entry points) rejects an unused import, so the subprocess holder
/// imports only what it names.
#[cfg(unix)]
const HOLD_HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
"#;

fn program(body: &str) -> String {
    format!("{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n")
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-fsd-{tag}-{}", std::process::id()));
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
        .map(|o| o.status.success())
        .unwrap_or(false);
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
    let code = cmd_transpile(src).expect("program transpiles");
    let dir = scratch(&format!("{tag}-phpsrc"));
    let file = dir.join("prog.php");
    std::fs::write(&file, code).unwrap();
    let out = std::process::Command::new(php)
        .arg(&file)
        .output()
        .expect("php runs");
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Run `make(root)` on every leg, each in a fresh `root` prepared by `setup`, and assert `expected`
/// plus `check(root)` after each run.
fn every_leg(
    tag: &str,
    setup: impl Fn(&Path),
    make: impl Fn(&str) -> String,
    expected: &str,
    check: impl Fn(&Path),
) {
    let php = php_bin();
    let legs: [&str; 3] = ["tree", "vm", "php"];
    for leg in legs {
        let root = scratch(&format!("{tag}-{leg}"));
        setup(&root);
        // A Windows path's `\` would read as escapes inside a phorj string literal; Windows takes `/`.
        let src = make(&root.to_str().unwrap().replace('\\', "/"));
        let got = match leg {
            "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
            "vm" => cmd_run(&src).expect("runs on the VM"),
            _ => match &php {
                Some(php) => run_php(php, &src, tag),
                None => {
                    let _ = std::fs::remove_dir_all(&root);
                    continue;
                }
            },
        };
        assert_eq!(got, expected, "{leg} leg output");
        check(&root);
        let _ = std::fs::remove_dir_all(&root);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn write_atomic_replaces_whole_and_leaves_no_temp_file() {
    every_leg(
        "atomic",
        |root| std::fs::create_dir(root.join("sub")).unwrap(),
        |root| {
            program(&format!(
                r#"  try {{
    FileSystem.writeAtomic("{root}/a.json", "one");
    Output.printLine(FileSystem.readText("{root}/a.json"));
    FileSystem.writeAtomic("{root}/a.json", "two, longer");
    Output.printLine(FileSystem.readText("{root}/a.json"));
    FileSystem.writeAtomic("{root}/a.json", "");
    Output.printLine("empty {{FileSystem.size("{root}/a.json")}}");
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ FileSystem.writeAtomic("{root}/missing/a.json", "x"); }}
  catch (FileSystemNotFoundError e) {{ Output.printLine("missing folder: not found"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ FileSystem.writeAtomic("{root}/sub", "x"); }}
  catch (FileSystemIsADirectoryError e) {{ Output.printLine("a folder: is a directory"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "one\ntwo, longer\nempty 0\nmissing folder: not found\na folder: is a directory\n",
        // DEC-716: no folder was created; no temp file is left beside the target.
        |root| assert_eq!(names(root), ["a.json", "sub"], "only the target remains"),
    );
}

/// DEC-715: the replaced file keeps its mode; a new file gets the umask mode.
#[cfg(unix)]
#[test]
fn write_atomic_keeps_the_replaced_files_mode() {
    use std::os::unix::fs::PermissionsExt;
    every_leg(
        "mode",
        |root| {
            let p = root.join("private.json");
            std::fs::write(&p, "old").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
            let q = root.join("open.json");
            std::fs::write(&q, "old").unwrap();
            std::fs::set_permissions(&q, std::fs::Permissions::from_mode(0o644)).unwrap();
        },
        |root| {
            program(&format!(
                r#"  try {{
    FileSystem.writeAtomic("{root}/private.json", "new");
    FileSystem.writeAtomic("{root}/open.json", "new");
    LinkInfo i = FileSystem.linkInfo("{root}/private.json");
    Output.printLine("private {{i.mode}}");
    Output.printLine("open {{FileSystem.linkInfo("{root}/open.json").mode}}");
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "private 384\nopen 420\n",
        |root| {
            let m = |n: &str| {
                std::fs::metadata(root.join(n))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o7777
            };
            assert_eq!(m("private.json"), 0o600);
            assert_eq!(m("open.json"), 0o644);
        },
    );
}

#[test]
fn create_new_never_overwrites_and_keeps_exact_bytes() {
    every_leg(
        "create",
        |root| std::fs::write(root.join("raw.bin"), b"ok\xff\xfe").unwrap(),
        |root| {
            program(&format!(
                r#"  try {{
    FileSystem.createNew("{root}/b.json", "first");
    Output.printLine(FileSystem.readText("{root}/b.json"));
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ FileSystem.createNew("{root}/b.json", "second"); }}
  catch (FileSystemAlreadyExistsError e) {{ Output.printLine("exists: kept"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ FileSystem.createNew("{root}/missing/b.json", "x"); }}
  catch (FileSystemNotFoundError e) {{ Output.printLine("missing folder: not found"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{
    bytes raw = FileSystem.readBytes("{root}/raw.bin");
    FileSystem.createNewBytes("{root}/torn.bin", Bytes.slice(raw, 2, 4));
    Output.printLine("torn {{Bytes.length(FileSystem.readBytes("{root}/torn.bin"))}}");
    FileSystem.createNewBytes("{root}/torn.bin", raw);
  }} catch (FileSystemAlreadyExistsError e) {{ Output.printLine("bytes exists"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "first\nexists: kept\nmissing folder: not found\ntorn 2\nbytes exists\n",
        |root| {
            assert_eq!(std::fs::read(root.join("torn.bin")).unwrap(), b"\xff\xfe");
            // The refused second createNew kept the first content.
            assert_eq!(
                std::fs::read_to_string(root.join("b.json")).unwrap(),
                "first"
            );
            assert_eq!(
                names(root),
                ["b.json", "raw.bin", "torn.bin"],
                "no temp left"
            );
        },
    );
}

/// A dangling symlink holds the name: `createNew` must not write through it (O_EXCL semantics).
#[cfg(unix)]
#[test]
fn create_new_refuses_a_dangling_symlink() {
    every_leg(
        "dangling",
        |root| std::os::unix::fs::symlink(root.join("nowhere"), root.join("link")).unwrap(),
        |root| {
            program(&format!(
                r#"  try {{ FileSystem.createNew("{root}/link", "x"); Output.printLine("wrote"); }}
  catch (FileSystemAlreadyExistsError e) {{ Output.printLine("exists"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "exists\n",
        |root| {
            assert!(
                !root.join("nowhere").exists(),
                "nothing written through the link"
            )
        },
    );
}

#[cfg(unix)]
#[test]
fn link_info_reports_lstat_facts() {
    every_leg(
        "lstat",
        |root| {
            std::fs::write(root.join("f.txt"), "12345").unwrap();
            std::fs::create_dir(root.join("d")).unwrap();
            std::os::unix::fs::symlink(root.join("f.txt"), root.join("l")).unwrap();
        },
        |root| {
            program(&format!(
                r#"  try {{
    LinkInfo f = FileSystem.linkInfo("{root}/f.txt");
    Output.printLine("file link={{f.isLink}} file={{f.isFile}} size={{f.size}}");
    LinkInfo d = FileSystem.linkInfo("{root}/d");
    Output.printLine("dir link={{d.isLink}} file={{d.isFile}}");
    LinkInfo l = FileSystem.linkInfo("{root}/l");
    Output.printLine("link link={{l.isLink}} file={{l.isFile}}");
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ discard FileSystem.linkInfo("{root}/absent"); }}
  catch (FileSystemNotFoundError e) {{ Output.printLine("absent: not found"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "file link=false file=true size=5\ndir link=false file=false\nlink link=true file=false\nabsent: not found\n",
        |_| {},
    );
}

#[test]
fn append_durable_appends_and_never_creates() {
    every_leg(
        "append",
        |root| {
            std::fs::write(root.join("log.jsonl"), "a\n").unwrap();
            std::fs::create_dir(root.join("d")).unwrap();
        },
        |root| {
            program(&format!(
                r#"  try {{
    FileSystem.appendDurable("{root}/log.jsonl", "b\n");
    FileSystem.appendDurable("{root}/log.jsonl", "c\n");
    Output.printLine(FileSystem.readText("{root}/log.jsonl"));
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ FileSystem.appendDurable("{root}/absent.jsonl", "x\n"); }}
  catch (FileSystemNotFoundError e) {{ Output.printLine("absent: not found"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{ FileSystem.appendDurable("{root}/d", "x\n"); }}
  catch (FileSystemIsADirectoryError e) {{ Output.printLine("a folder: is a directory"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "a\nb\nc\n\nabsent: not found\na folder: is a directory\n",
        // DEC-716: appendDurable never creates the file.
        |root| {
            assert!(
                !root.join("absent.jsonl").exists(),
                "the absent file stays absent"
            )
        },
    );
}

/// DEC-712: the `<<NotSynced>>` marker maps to its own catchable subclass of `FileSystemError`.
#[test]
fn not_synced_is_its_own_file_system_error() {
    every_leg(
        "notsynced",
        |_| {},
        |_| {
            program(
                r#"  try { FileSystemError.fail("<<NotSynced>>replaced"); }
  catch (FileSystemNotSyncedError e) { Output.printLine("not synced: {e.message}"); }
  catch (FileSystemError e) { Output.printLine("unexpected: {e.message}"); }
  try { FileSystemError.fail("<<NotSynced>>again"); }
  catch (FileSystemError e) { Output.printLine("still a file-system error"); }"#,
            )
        },
        "not synced: replaced\nstill a file-system error\n",
        |_| {},
    );
}

/// DEC-713: a repeat call in the same process is `true`; `withLock`/`tryWithLock` on a path this
/// process holds for its lifetime throw instead of waiting on the process's own lock.
#[test]
fn lock_for_process_is_reentrant_and_guards_scoped_locks() {
    every_leg(
        "plock",
        |_| {},
        |root| {
            program(&format!(
                r#"  try {{
    Output.printLine("first {{FileSystem.lockForProcess("{root}/serve.lock")}}");
    Output.printLine("again {{FileSystem.lockForProcess("{root}/serve.lock")}}");
    Output.printLine("other {{FileSystem.lockForProcess("{root}/other.lock")}}");
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}
  try {{
    discard FileSystem.withLock("{root}/serve.lock", function(): int throws FileSystemError {{ return 1; }});
    Output.printLine("withLock ran");
  }} catch (FileSystemError e) {{ Output.printLine("withLock refused"); }}
  try {{
    discard FileSystem.tryWithLock("{root}/serve.lock", function(): int throws FileSystemError {{ return 1; }});
    Output.printLine("tryWithLock ran");
  }} catch (FileSystemError e) {{ Output.printLine("tryWithLock refused"); }}
  try {{
    int n = FileSystem.withLock("{root}/free.lock", function(): int throws FileSystemError {{ return 7; }});
    Output.printLine("free {{n}}");
  }} catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
            ))
        },
        "first true\nagain true\nother true\nwithLock refused\ntryWithLock refused\nfree 7\n",
        |_| {},
    );
}

/// The acceptance of R3: a Phorj process and a PHP process `flock`-ing the same file exclude each
/// other, in both directions.
#[cfg(unix)]
#[test]
fn lock_for_process_excludes_a_php_holder_and_is_seen_by_php() {
    let Some(php) = php_bin() else { return };
    let root = scratch("interop");
    let lock = root.join("serve.lock");
    let lock_s = lock.to_str().unwrap().to_string();

    // 1. A PHP process holds the flock: lockForProcess answers false on both native legs.
    let held = root.join("php-holds");
    let mut holder = std::process::Command::new(&php)
        .arg("-r")
        .arg(format!(
            "$h = fopen('{lock_s}', 'c'); flock($h, LOCK_EX); touch('{}'); sleep(10);",
            held.display()
        ))
        .spawn()
        .expect("php holder starts");
    wait_for(&held);
    let probe = program(&format!(
        r#"  try {{ Output.printLine("got {{FileSystem.lockForProcess("{lock_s}")}}"); }}
  catch (FileSystemError e) {{ Output.printLine("unexpected: {{e.message}}"); }}"#
    ));
    assert_eq!(cmd_treewalk(&probe).unwrap(), "got false\n", "tree-walker");
    assert_eq!(cmd_run(&probe).unwrap(), "got false\n", "VM");
    let _ = holder.kill();
    let _ = holder.wait();

    // 2. A `phg` process holds it for its lifetime: PHP's non-blocking probe is refused, then
    //    succeeds once that process has exited.
    let lock2 = root.join("serve2.lock");
    let lock2_s = lock2.to_str().unwrap().to_string();
    let marker = root.join("phg-holds");
    let src = format!(
        "{}import Core.Time;\nimport Core.Time.Duration;\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n  try {{ if (FileSystem.lockForProcess(\"{lock2_s}\")) {{ FileSystem.writeText(\"{}\", \"x\"); }} }}\n  catch (FileSystemError e) {{ Output.printLine(\"unexpected\"); }}\n  Time.sleep(Duration.seconds(10));\n}}\n",
        HOLD_HEAD,
        marker.display()
    );
    let prog = root.join("hold.phg");
    std::fs::write(&prog, src).unwrap();
    let mut phg = std::process::Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("run")
        .arg(&prog)
        .spawn()
        .expect("phg holder starts");
    wait_for(&marker);
    let php_probe = |path: &str| {
        let out = std::process::Command::new(&php)
            .arg("-r")
            .arg(format!(
                "$h = fopen('{path}', 'c'); echo flock($h, LOCK_EX | LOCK_NB) ? 'free' : 'held';"
            ))
            .output()
            .expect("php probe runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert_eq!(
        php_probe(&lock2_s),
        "held",
        "PHP sees the phg process's lock"
    );
    let _ = phg.kill();
    let _ = phg.wait();
    assert_eq!(
        php_probe(&lock2_s),
        "free",
        "released when the process ends"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
fn wait_for(p: &Path) {
    for _ in 0..100 {
        if p.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{} never appeared", p.display());
}
