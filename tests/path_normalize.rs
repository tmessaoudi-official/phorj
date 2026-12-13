//! G11b (DEC-743) — `Path.normalize(p)` folds a path by its text alone, with the rules of POSIX
//! `normpath`: `.` dropped, `..` folded against the component before it (never above `/`; kept at the
//! front of a relative path), doubled `/` collapsed, a trailing `/` dropped, `""` read as `.`, and two
//! leading slashes kept as two (POSIX leaves `//` implementation-defined; three or more become one).
//!
//! The expected values come from Python's `posixpath.normpath` (3.13), the function the ported
//! application calls; the corpus is 33 pinned edge cases plus 114 random ones (seed 7). Each case runs
//! on the tree-walker, the VM and the transpiled PHP.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

/// (input, posixpath.normpath(input))
const CASES: &[(&str, &str)] = &[
    ("", "."),
    (".", "."),
    ("..", ".."),
    ("/", "/"),
    ("//", "//"),
    ("///", "/"),
    ("////", "/"),
    ("/..", "/"),
    ("/../a", "/a"),
    ("//a", "//a"),
    ("//a/..", "//"),
    ("///a", "/a"),
    ("a/..", "."),
    ("a/../..", ".."),
    ("../a", "../a"),
    ("../../a/b", "../../a/b"),
    ("a/./b", "a/b"),
    ("a//b", "a/b"),
    ("a/b/", "a/b"),
    ("a/b/.", "a/b"),
    ("a/b/..", "a"),
    ("./a", "a"),
    ("./", "."),
    ("/./", "/"),
    ("a/../b/../c", "c"),
    ("/a/b/../../..", "/"),
    ("foo/../../bar", "../bar"),
    (".hidden/..", "."),
    ("a/.../b", "a/.../b"),
    ("a/..b/c", "a/..b/c"),
    ("a\\b/../c", "c"),
    ("/décks/x/../y", "/décks/y"),
    ("a/b/c/../../d/./e//", "a/d/e"),
    (".../.", "..."),
    (".../...", ".../..."),
    (".../.../.../a/..", ".../.../..."),
    ("...//", "..."),
    (".../a", ".../a"),
    (".../a/../.", "..."),
    (".../b/../c.d/b", ".../c.d/b"),
    ("../", ".."),
    ("../.../.../c.d//b", "../.../.../c.d/b"),
    (".././/a/a/", "../a/a"),
    ("../a/b/a", "../a/b/a"),
    ("../c.d/", "../c.d"),
    ("../c.d/.", "../c.d"),
    ("../c.d/.../b/", "../c.d/.../b"),
    ("./../.../b/./..", "../..."),
    ("./../c.d/.../.", "../c.d/..."),
    ("././b//c.d", "b/c.d"),
    (".///./b", "b"),
    (".//b/..././a/", "b/.../a"),
    ("./b/...//a", "b/.../a"),
    ("/.", "/"),
    ("/../../../.../a/.../", "/.../a/..."),
    ("/.././../b/b/", "/b/b"),
    ("/.././a/...", "/a/..."),
    ("/../c.d/...", "/c.d/..."),
    ("/./.../../b/", "/b"),
    ("//.", "//"),
    ("//...", "//..."),
    ("//../", "//"),
    ("//.././.", "//"),
    ("//../b/a", "//b/a"),
    ("//../c.d/b/a/...", "//c.d/b/a/..."),
    ("//./.../../...", "//..."),
    ("//./.../b/../", "//..."),
    ("//./a", "//a"),
    ("//./a/...", "//a/..."),
    ("//./c.d", "//c.d"),
    ("///..", "/"),
    ("///.../.../.../b/a/a", "/.../.../.../b/a/a"),
    ("///.../../b", "/b"),
    ("///.../b", "/.../b"),
    ("///../../", "/"),
    ("///../.././a", "/a"),
    ("///../c.d//b//", "/c.d/b"),
    ("///./", "/"),
    ("///./..", "/"),
    ("///./../../../c.d/", "/c.d"),
    ("///./b///b/a", "/b/b/a"),
    ("///a/../a/b/c.d", "/a/b/c.d"),
    ("///a/a/c.d/b/", "/a/a/c.d/b"),
    ("///a/c.d/b", "/a/c.d/b"),
    ("///b/../.../", "/..."),
    ("///b/../././c.d", "/c.d"),
    ("///b/./", "/b"),
    ("///b//../b/..", "/"),
    ("///b/a///.../b", "/b/a/.../b"),
    ("///c.d", "/c.d"),
    ("///c.d//../../../..", "/"),
    ("///c.d/a/c.d", "/c.d/a/c.d"),
    ("//a/", "//a"),
    ("//a/...//.../b/..", "//a/.../..."),
    ("//a/...//a", "//a/.../a"),
    ("//a/./c.d/", "//a/c.d"),
    ("//a//c.d", "//a/c.d"),
    ("//b", "//b"),
    ("//b/b/../../.", "//"),
    ("//c.d/", "//c.d"),
    ("//c.d/../", "//"),
    ("//c.d/a", "//c.d/a"),
    ("/a", "/a"),
    ("/a/", "/a"),
    ("/a/./", "/a"),
    ("/b/.../", "/b/..."),
    ("/b/.../a/a", "/b/.../a/a"),
    ("/b/../.", "/"),
    ("/b/a/../a", "/b/a"),
    ("/b/a/../c.d//b/", "/b/c.d/b"),
    ("/b/c.d", "/b/c.d"),
    ("/c.d", "/c.d"),
    ("/c.d/a/.../c.d/./", "/c.d/a/.../c.d"),
    ("/c.d/c.d/./.", "/c.d/c.d"),
    ("a", "a"),
    ("a/", "a"),
    ("a/...", "a/..."),
    ("a/../.../.", "..."),
    ("a/.././", "."),
    ("a/../a/././", "a"),
    ("a/././.", "a"),
    ("a/.//..", "."),
    ("a//b/../...", "a/..."),
    ("a//b/a/a/", "a/b/a/a"),
    ("a/a/.../..././...", "a/a/.../.../..."),
    ("a/a/a//b", "a/a/a/b"),
    ("a/b", "a/b"),
    ("a/c.d/.../a/../c.d/", "a/c.d/.../c.d"),
    ("b", "b"),
    ("b/", "b"),
    ("b/.", "b"),
    ("b/./b", "b/b"),
    ("b/a//b/./.", "b/a/b"),
    ("b/c.d/.../", "b/c.d/..."),
    ("c.d", "c.d"),
    ("c.d/..", "."),
    ("c.d/../a", "a"),
    ("c.d/../a/b", "a/b"),
    ("c.d/../a/c.d/a", "a/c.d/a"),
    ("c.d/./../b//", "b"),
    ("c.d/b", "c.d/b"),
    ("c.d/b/.../c.d/.", "c.d/b/.../c.d"),
    ("c.d/b/./../", "c.d"),
    ("c.d/b//a/", "c.d/b/a"),
    ("c.d/b/b/.../../", "c.d/b/b"),
    ("c.d/c.d/b/.../...", "c.d/c.d/b/.../..."),
    ("c.d/c.d/c.d/a/c.d", "c.d/c.d/c.d/a/c.d"),
];

fn phorj_literal(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn program() -> String {
    let mut body = String::new();
    for (input, _) in CASES {
        body.push_str(&format!(
            "  Output.printLine(\"[\" + Path.normalize({}) + \"]\");\n",
            phorj_literal(input)
        ));
    }
    format!(
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Core.Path;\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}}}\n"
    )
}

fn expected() -> String {
    CASES
        .iter()
        .map(|(_, want)| format!("[{want}]\n"))
        .collect()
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

#[test]
fn normalize_matches_posix_normpath_on_every_leg() {
    assert!(CASES.len() > 100, "the corpus is loaded");
    let src = program();
    let want = expected();
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), want, "tree leg");
    assert_eq!(cmd_run(&src).expect("vm"), want, "vm leg");
    if let Some(php) = php_bin() {
        let dir = std::env::temp_dir().join(format!("phorj-normalize-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("prog.php");
        std::fs::write(&file, cmd_transpile(&src).expect("transpiles")).unwrap();
        let out = std::process::Command::new(php)
            .arg(&file)
            .output()
            .expect("php runs");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            out.status.success(),
            "php: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), want, "php leg");
    }
}
