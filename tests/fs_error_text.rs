//! DEC-842: a file error's `message` is Phorj's own and the same on every leg; what the system said is its
//! `systemMessage`, null when the reason is Phorj's own. `fs_every_shape.rs` compares both for every verb on
//! every kind of path; here are the paths that look like the marker, `FileSystemError.fail` itself, and the
//! reasons no shape of a path gives.
#![cfg(unix)]

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::fs;
use std::path::PathBuf;

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Bytes;
import Core.FileSystemModule; import Core.FileSystemModule.FileSystem; import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemIoError; import Core.FileSystemModule.FileSystemNotFoundError;
function told(string what, () => void throws FileSystemError call): void {
  try { call(); Output.printLine("{what} ok"); }
  catch (FileSystemNotFoundError e) { Output.printLine("{what} NotFound {e.message} | {e.systemMessage ?? "none"}"); }
  catch (FileSystemIoError e) { Output.printLine("{what} Io {e.message} | {e.systemMessage ?? "none"}"); }
  catch (FileSystemError e) { Output.printLine("{what} other {e.message} | {e.systemMessage ?? "none"}"); }
}
"#;

/// The body on the tree-walker, the VM and PHP, each in a fresh folder `ROOT`; what each printed.
fn legs(tag: &str, body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for leg in ["tree", "vm", "php"] {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let root: PathBuf = root.join(format!("phorj-fse-{tag}-{leg}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("d")).unwrap();
        fs::write(root.join("f"), "text\n").unwrap();
        fs::write(root.join("bin"), b"\xff\n").unwrap();
        let at = root.to_str().unwrap();
        let src =
            format!("{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n")
                .replace("ROOT", at);
        let text = match leg {
            "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
            "vm" => cmd_run(&src).expect("runs on the VM"),
            _ if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") => {
                eprintln!("SKIP php leg");
                continue;
            }
            _ => {
                let program = root.join("p.php");
                fs::write(&program, cmd_transpile(&src).expect("transpiles")).unwrap();
                let bin = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
                let run = std::process::Command::new(&bin)
                    .args(["-d", "display_errors=1"])
                    .arg(&program)
                    .output();
                let run = match run {
                    Ok(run) => run,
                    Err(e) if std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1") => {
                        eprintln!("SKIP php leg: {e}");
                        continue;
                    }
                    Err(e) => panic!("php required but not found: {e}"),
                };
                assert!(run.status.success(), "{run:?}");
                String::from_utf8(run.stdout).unwrap()
            }
        };
        out.push(text.replace(at, "ROOT"));
        fs::remove_dir_all(&root).unwrap();
    }
    out
}

fn every_leg(tag: &str, body: &str, expected: &str) {
    for (i, got) in legs(tag, body).iter().enumerate() {
        assert_eq!(got, expected, "leg {i}");
    }
}

/// The marker is read once, from the front: a path that looks like one stays in the message as written.
#[test]
fn a_path_that_looks_like_the_marker_stays_in_the_message() {
    every_leg(
        "marker",
        r#"  for (string p in ["ROOT/<<NotFound>>x", "ROOT/a>>b", "ROOT/a: b", "ROOT/a`b", "ROOT/a\nb", "<<Io:x>>"]) {
    told("read", function(): void throws FileSystemError { discard FileSystem.readText(p)?; });
  }"#,
        "read NotFound Core.FileSystemModule.readText: `ROOT/<<NotFound>>x` | No such file or directory\n\
         read NotFound Core.FileSystemModule.readText: `ROOT/a>>b` | No such file or directory\n\
         read NotFound Core.FileSystemModule.readText: `ROOT/a: b` | No such file or directory\n\
         read NotFound Core.FileSystemModule.readText: `ROOT/a`b` | No such file or directory\n\
         read NotFound Core.FileSystemModule.readText: `ROOT/a\nb` | No such file or directory\n\
         read NotFound Core.FileSystemModule.readText: `<<Io:x>>` | No such file or directory\n",
    );
}

/// A program may call it too. A text with no known kind in front is the message, whole.
#[test]
fn fail_reads_a_marker_only_where_there_is_one() {
    every_leg(
        "fail",
        r#"  for (string m in ["<<NotFound>>gone", "<<NotFound:it said: no>>gone", "<<NotFound:>>gone",
    "<<Unknown>>x", "<<NotFound", "NotFound>>x", "plain", "", "<<>>", "<<NotFound>>a>>b"]) {
    told("fail", function(): void throws FileSystemError { FileSystemError.fail(m)?; });
  }"#,
        "fail NotFound gone | none\nfail NotFound gone | it said: no\nfail NotFound gone | \n\
         fail other <<Unknown>>x | none\nfail other <<NotFound | none\nfail other NotFound>>x | none\n\
         fail other plain | none\nfail other  | none\nfail other <<>> | none\n\
         fail NotFound a>>b | none\n",
    );
}

/// The reasons that are Phorj's own: no system said anything.
#[test]
fn a_reason_of_phorj_itself_comes_with_no_system_message() {
    every_leg(
        "own",
        r#"  told("text", function(): void throws FileSystemError { discard FileSystem.readText("ROOT/bin")?; });
  told("each", function(): void throws FileSystemError { FileSystem.forEachLine("ROOT/d", function(string l): void {})?; });
  told("copy", function(): void throws FileSystemError { FileSystem.copy("/dev/null", "ROOT/c")?; });
  told("append", function(): void throws FileSystemError { FileSystem.appendDurable("ROOT/none", "x")?; });
  told("new", function(): void throws FileSystemError { FileSystem.createNew("ROOT/none/f", "x")?; });"#,
        "text Io Core.FileSystemModule.readText: `ROOT/bin`: not UTF-8, use readBytes | none\n\
         each other Core.FileSystemModule.forEachLine: `ROOT/d`: a folder is at this path | none\n\
         copy Io Core.FileSystemModule.copy: `/dev/null`: not a regular file | none\n\
         append NotFound Core.FileSystemModule.appendDurable: `ROOT/none`: the file does not exist (appendDurable never creates it) | none\n\
         new NotFound Core.FileSystemModule.createNew: `ROOT/none/f`: its folder does not exist | none\n",
    );
}

/// No system call takes a path that holds a NUL byte, so no system says why: every verb answers alike.
/// (Not `removeDirAll`: a leg that cut the path at the byte would remove what is before it.)
#[test]
fn a_path_with_a_nul_byte_is_refused_in_one_way() {
    let mut body = String::from("  string p = \"ROOT/f\\u{0}x\";\n");
    let verbs = [
        "discard FileSystem.readText(p)?;",
        "discard FileSystem.readBytes(p)?;",
        "discard FileSystem.size(p)?;",
        "discard FileSystem.listDir(p)?;",
        "discard FileSystem.realPath(p)?;",
        "discard FileSystem.linkInfo(p)?;",
        "for (string l in FileSystem.lines(p)) {}",
        "FileSystem.forEachLine(p, function(string l): void {})?;",
        "FileSystem.writeText(p, \"x\")?;",
        "FileSystem.appendText(p, \"x\")?;",
        "FileSystem.writeAtomic(p, \"x\")?;",
        "FileSystem.createNew(p, \"x\")?;",
        "FileSystem.appendDurable(p, \"x\")?;",
        "FileSystem.setMode(p, 0o600)?;",
        "FileSystem.createDir(p)?;",
        "FileSystem.createDir(p, mode: 0o700)?;",
        "FileSystem.removeDir(p)?;",
        "FileSystem.delete(p)?;",
        "discard FileSystem.lockForProcess(p)?;",
        "FileSystem.copy(p, \"ROOT/c\")?;",
        "FileSystem.copy(\"ROOT/f\", p)?;",
        "FileSystem.move(p, \"ROOT/c\")?;",
        "FileSystem.copyNew(\"ROOT/f\", p)?;",
        "FileSystem.copyAtomic(p, \"ROOT/c\")?;",
    ];
    for (i, call) in verbs.iter().enumerate() {
        body.push_str(&format!(
            "  told(\"{i}\", function(): void throws FileSystemError {{ {call} }});\n"
        ));
    }
    let told = legs("nul", &body);
    let mut wrong = Vec::new();
    for (leg, text) in told.iter().enumerate() {
        assert_eq!(text.lines().count(), verbs.len(), "{text}");
        for (i, line) in text.lines().enumerate() {
            if !line.starts_with(&format!("{i} Io Core.FileSystemModule."))
                || !line.ends_with("`: a path holds a NUL byte | none")
            {
                wrong.push(format!("leg {leg} {}: {line:?}", verbs[i]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    for text in &told[1..] {
        assert_eq!(text, &told[0]);
    }
}

/// A program's own error of the family: the system said nothing of it, and only the library says what it did.
#[test]
fn an_error_of_the_program_may_extend_the_family() {
    let head = HEAD.replace(
        "function told",
        "class QuotaError extends FileSystemError { constructor(string message) { parent.constructor(message); } }\nfunction told",
    );
    let main = |body: &str| {
        format!("{head}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n")
    };
    let src = main(
        r#"told("own", function(): void throws FileSystemError { throw new QuotaError("too much"); });"#,
    );
    assert_eq!(cmd_run(&src).unwrap(), "own other too much | none\n");
    assert_eq!(cmd_treewalk(&src).unwrap(), "own other too much | none\n");
    assert!(cmd_transpile(&src).is_ok());
    let set = main(
        r#"QuotaError e = new QuotaError("m"); e.systemMessage = "x"; Output.printLine(e.message);"#,
    );
    let refused = cmd_run(&set).unwrap_err();
    assert!(refused.contains("systemMessage"), "{refused}");
}

/// Two of the system's reasons are one kind: the words still say which. `/proc` refuses a mode change to
/// anyone, root included.
#[cfg(target_os = "linux")]
#[test]
fn a_refusal_names_the_words_of_its_own_reason() {
    every_leg(
        "eperm",
        r#"  told("mode", function(): void throws FileSystemError { FileSystem.setMode("/proc/self/status", 292)?; });"#,
        "mode other Core.FileSystemModule.setMode: `/proc/self/status` | Operation not permitted\n",
    );
}
