//! A path that reads as a PHP stream (`php://memory`, `data:x`, `file:///x`) names a file on every leg.
//! Each program runs through the shipped binary in a fresh folder, because such a name is relative.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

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

fn output(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{cmd:?} failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Every file and folder under `root`, sorted.
fn tree(root: &Path, at: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(at).unwrap() {
        let p = e.unwrap().path();
        out.push(p.strip_prefix(root).unwrap().to_str().unwrap().to_string());
        if p.is_dir() {
            tree(root, &p, out);
        }
    }
    out.sort();
}

/// Runs `src` on every leg, each in a fresh folder; asserts its output and the files it leaves.
fn every_leg(tag: &str, src: &str, expected: &str, left: &[&str]) {
    let phg = env!("CARGO_BIN_EXE_phg");
    let base: PathBuf =
        std::env::temp_dir().join(format!("phorj-names-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let file = base.join("p.phg");
    std::fs::write(&file, src).unwrap();
    let prog = base.join("p.php");
    std::fs::write(&prog, output(Command::new(phg).arg("transpile").arg(&file))).unwrap();
    let mut legs = vec![
        (
            "tree",
            vec![phg.to_string(), "run".into(), "--tree-walker".into()],
            &file,
        ),
        ("vm", vec![phg.to_string(), "run".into()], &file),
    ];
    if let Some(php) = php_bin() {
        legs.push((
            "php",
            vec![php, "-d".into(), "display_errors=1".into()],
            &prog,
        ));
    }
    for (leg, cmd, program) in legs {
        let cwd = base.join(leg);
        std::fs::create_dir_all(&cwd).unwrap();
        let got = output(
            Command::new(&cmd[0])
                .args(&cmd[1..])
                .arg(program)
                .current_dir(&cwd),
        );
        assert_eq!(got, expected, "{leg} leg output");
        let mut found = Vec::new();
        tree(&cwd, &cwd, &mut found);
        assert_eq!(found, left, "{leg} leg files");
    }
    let _ = std::fs::remove_dir_all(&base);
}

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
"#;

/// The body of `main`, with every file error printed.
fn program(imports: &str, body: &str) -> String {
    format!(
        "{HEAD}{imports}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n  try {{\n{body}\n  }} catch (FileSystemError e) {{ Output.printLine(\"unexpected: {{e.message}}\"); }}\n}}\n"
    )
}

#[test]
fn a_stream_name_is_a_file_for_every_verb() {
    for (tag, dir) in [
        ("php", "php:"),
        ("file", "file:"),
        ("unknown", "x+y-z.1:"),
        ("http", "http:"),
    ] {
        let body = r#"
    FileSystem.createDir("ROOT//in/sub");
    FileSystem.writeText("ROOT//memory", "one\n");
    FileSystem.appendText("ROOT//memory", "two\n");
    Output.print(FileSystem.readText("ROOT//memory"));
    Output.printLine("{FileSystem.readBytes("ROOT//memory").length()} {FileSystem.size("ROOT//memory")}");
    FileSystem.forEachLine("ROOT//memory", function(string l): void { Output.printLine("<{l}>"); });
    foreach (FileSystem.lines("ROOT//memory") as string l) { Output.printLine("[{l}]"); }
    Output.printLine("{FileSystem.realPath("ROOT//memory").contains("/ROOT/memory")}");
    FileSystem.writeBytes("ROOT//in/raw", Bytes.fromString("r"));
    FileSystem.createNewBytes("ROOT//in/raw2", Bytes.fromString("r2"));
    FileSystem.createDir("ROOT//in/closed", 0o700);
    Option<int> tried = FileSystem.tryWithLock("ROOT//lock", function(): int { return 8; });
    int eight = match (tried) { Option.Some(n) => n, Option.None => 0 };
    Output.printLine("{eight}");
    Output.printLine("{FileSystem.exists("ROOT//memory")} {FileSystem.isFile("ROOT//memory")} {FileSystem.isDir("ROOT//in")}");
    FileSystem.copy("ROOT//memory", "ROOT//copied");
    FileSystem.move("ROOT//copied", "ROOT//moved");
    FileSystem.copyAtomic("ROOT//moved", "ROOT//in/a");
    FileSystem.copyNew("ROOT//moved", "ROOT//in/b");
    FileSystem.writeAtomic("ROOT//in/c", "c");
    FileSystem.createNew("ROOT//in/d", "d");
    FileSystem.appendDurable("ROOT//in/d", "d");
    FileSystem.setMode("ROOT//in/d", 0o600);
    Output.printLine("{FileSystem.linkInfo("ROOT//in/d").mode} {FileSystem.readText("ROOT//in/d")}");
    Output.printLine(String.join(FileSystem.listDir("ROOT//in"), ","));
    Output.printLine(String.join(FileSystem.walk("ROOT//"), ","));
    int locked = FileSystem.withLock("ROOT//lock", function(): int { return 7; });
    Output.printLine("{locked}");
    Output.printLine("{FileSystem.lockForProcess("ROOT//mine")}");
    FileSystem.delete("ROOT//in/a");
    FileSystem.removeDir("ROOT//in/sub");
    FileSystem.createDir("ROOT//gone/deep");
    FileSystem.removeDirAll("ROOT//gone");"#
            .replace("ROOT", dir);
        let left: Vec<String> = [
            "",
            "/in",
            "/in/b",
            "/in/c",
            "/in/closed",
            "/in/d",
            "/in/raw",
            "/in/raw2",
            "/lock",
            "/memory",
            "/mine",
            "/moved",
        ]
        .iter()
        .map(|f| format!("{dir}{f}"))
        .collect();
        every_leg(
            tag,
            &program(
                "import Core.String;\nimport Core.Bytes;\nimport Core.Option;\n",
                &body,
            ),
            "one\ntwo\n8 8\n<one>\n<two>\n[one]\n[two]\ntrue\n8\ntrue true true\n384 dd\n\
             a,b,c,closed,d,raw,raw2,sub\n\
             in/a,in/b,in/c,in/d,in/raw,in/raw2,lock,memory,moved\n7\ntrue\n",
            &left.iter().map(String::as_str).collect::<Vec<_>>(),
        );
    }
}

/// What an error shows is the path as the program wrote it.
#[test]
fn an_error_shows_the_path_as_written() {
    every_leg(
        "error",
        &program(
            "import Core.String;\n",
            r#"
    try { Output.print(FileSystem.readText("data:,hello")); }
    catch (FileSystemError e) { Output.printLine("{e.message.contains("`data:,hello`")}"); }
    try { Output.print(FileSystem.readText("DATA:,hello")); }
    catch (FileSystemError e) { Output.printLine("{e.message.contains("`DATA:,hello`")}"); }"#,
        ),
        "true\ntrue\n",
        &[],
    );
}

#[test]
fn the_plain_file_module_too() {
    every_leg(
        "plain",
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.File;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(File.read("data:,hello") ?? "none");
    File.write("data:,hello", "one");
    File.append("data:,hello", " two");
    Output.printLine(File.read("data:,hello") ?? "none");
    Output.printLine("{File.exists("data:,hello")} {File.size("data:,hello") ?? -1}");
    Output.printLine("{File.copy("data:,hello", "data:b")}");
    File.rename("data:b", "data:c");
    File.delete("data:,hello");
}
"#,
        "none\none two\ntrue 7\n7\n",
        &["data:c"],
    );
}

#[test]
fn a_log_file_too() {
    every_leg(
        "log",
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Log;
import Core.Log.Level;
import Core.Log.LogConfig;
import Core.Log.ChannelConfig;
import Core.Log.FileHandler;
import Core.Log.RotatingFileHandler;
import Core.Log.LineFormatter;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Log.configure(new LogConfig([new ChannelConfig("app", [
        new FileHandler("php://output", new Level.Debug(), new LineFormatter()),
        new RotatingFileHandler("php://rot", 4, 1, new Level.Debug(), new LineFormatter())
    ])]));
    Log.channel("app").warn("one");
    Log.channel("app").warn("two");
}
"#,
        "",
        &["php:", "php:/output", "php:/rot", "php:/rot.1"],
    );
}
