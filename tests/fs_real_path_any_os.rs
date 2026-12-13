//! G11 (DEC-743/744) on every OS, CI's `fs-windows` job included: `FileSystem.realPath` answers what
//! the OS's own canonical path is, in its ordinary form (no Windows `\\?\` prefix), and `.` resolves to
//! `Process.workingDirectory()`. The tree-walker and the VM only: the PHP leg is `tests/fs_real_path.rs`
//! (unix), and the `fs-windows` job has no PHP.

use phorj::cli::{cmd_run, cmd_treewalk};

fn program(dir: &str) -> String {
    // One plain Phorj literal, used by concatenation only: a literal nested in an interpolation hole is
    // unescaped twice, so a Windows backslash there would need four. Escape the backslashes and nothing
    // else (a temp path holds no `"` or `{`).
    let d = dir.replace('\\', "\\\\");
    format!(
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Process;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemNotFoundError;
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
  try {{
    string d = "{d}";
    string a = FileSystem.realPath(d + "/sub/../f");
    Output.printLine(a);
    bool same = a == FileSystem.realPath(d + "/f");
    Output.printLine("same: {{same}}");
    bool cwd = FileSystem.realPath(".") == FileSystem.realPath(Process.workingDirectory());
    Output.printLine("cwd: {{cwd}}");
    try {{
      discard FileSystem.realPath(d + "/missing");
    }} catch (FileSystemNotFoundError e) {{
      Output.printLine("missing: not found");
    }}
  }} catch (FileSystemError e) {{
    Output.printLine("unexpected: {{e.message}}");
  }}
}}
"#
    )
}

/// The ordinary form of `canonicalize`'s answer, written independently of the native's own strip.
fn ordinary(p: &std::path::Path) -> String {
    let s = p.to_str().expect("a UTF-8 temp path").to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

/// Off Windows the folder name holds a backslash, so the escaping `program` needs on Windows runs on Linux too.
#[cfg(not(windows))]
const MARK: &str = r"-back\slash-";
#[cfg(windows)]
const MARK: &str = "-";

#[test]
fn real_path_is_the_os_canonical_path_in_its_ordinary_form_on_every_os() {
    for leg in ["tree", "vm"] {
        let dir = std::env::temp_dir().join(format!(
            "phorj-realpath-any-{leg}{MARK}{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("f"), "x").unwrap();
        let src = program(dir.to_str().unwrap());
        let got = match leg {
            "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
            _ => cmd_run(&src).expect("runs on the VM"),
        };
        let want = format!(
            "{}\nsame: true\ncwd: true\nmissing: not found\n",
            ordinary(&std::fs::canonicalize(dir.join("f")).unwrap())
        );
        assert_eq!(got, want, "{leg} leg output");
        assert!(
            !got.starts_with(r"\\?\"),
            "{leg}: the verbatim prefix leaked"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
