//! The exceptions to byte identity are the rows of one table in `docs/INVARIANTS.md` (DEC-842): each names
//! its ruling and a test, and the resource limits it lists are what the legs do.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::collections::BTreeSet;
use std::path::Path;

fn read(path: &str) -> String {
    let whole = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&whole).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The table's rows, each as its cells.
fn rows() -> Vec<Vec<String>> {
    let doc = read("docs/INVARIANTS.md");
    let table = doc
        .split("<!-- byte-identity-exceptions -->")
        .nth(1)
        .and_then(|t| t.split("<!-- /byte-identity-exceptions -->").next())
        .expect("the table is marked");
    let row = |l: &str| -> Vec<String> {
        let cells = l.trim_matches('|').split('|');
        cells.map(|c| c.trim().to_string()).collect()
    };
    let lines = table.lines().filter(|l| l.starts_with('|'));
    lines.skip(2).map(row).collect()
}

#[test]
fn every_exception_names_a_ruling_and_a_test_that_exist() {
    let register = read("docs/research/full-audit/raw/C-decisions.md");
    let mut kinds = BTreeSet::new();
    for r in rows() {
        let [kind, what, ruling, test] = r.as_slice() else {
            panic!("a row has four cells: {r:?}");
        };
        kinds.insert(kind.clone());
        assert!(!what.is_empty(), "{r:?}");
        assert!(
            register.contains(&format!("| {ruling} |")),
            "{ruling} is no row of the register"
        );
        let (file, name) = test
            .trim_matches('`')
            .split_once("::")
            .unwrap_or_else(|| panic!("`file::test`: {test}"));
        assert!(
            read(file).contains(&format!("\nfn {name}() {{")),
            "{file} has no test `{name}`"
        );
    }
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        ["A wait under a signal", "Concurrency", "Resource limits"],
        "a new exception needs a ruling, and README.md and CLAUDE.md count them"
    );
    assert!(read("README.md").contains("three exceptions to `interpreter ≡ VM ≡ transpiled PHP`"));
    assert!(read("CLAUDE.md").contains("THREE disclosed exceptions"));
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

/// What the generated PHP prints, both streams, with `memory` as its limit.
fn php(tag: &str, src: &str, memory: &str) -> Option<String> {
    let php = php_bin()?;
    let file = std::env::temp_dir().join(format!("phorj-except-{tag}-{}.php", std::process::id()));
    std::fs::write(&file, cmd_transpile(src).expect("transpiles")).unwrap();
    let out = std::process::Command::new(php)
        .args(["-d", &format!("memory_limit={memory}")])
        .args(["-d", "display_errors=stderr"])
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&file);
    Some(String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

#[test]
fn a_call_deeper_than_the_limit_faults_natively_only() {
    let limit = phorj::limits::MAX_CALL_DEPTH;
    assert!(
        rows().iter().any(|r| r[1].contains(&limit.to_string())),
        "the table names the call limit, {limit}"
    );
    let calls = |n: usize| {
        format!(
            "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n\
             function down(int n): int {{ if (n == 0) {{ return 0; }} return 1 + down(n - 1); }}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{down({n})}}\"); }}\n"
        )
    };
    let within = calls(limit - 100);
    let shown = format!("{}\n", limit - 100);
    assert_eq!(cmd_run(&within).unwrap(), shown);
    assert_eq!(cmd_treewalk(&within).unwrap(), shown);
    let past = calls(limit + 100);
    for leg in [cmd_run(&past), cmd_treewalk(&past)] {
        let e = leg.expect_err("past the limit");
        assert!(e.contains("stack overflow"), "{e}");
    }
    if let Some(got) = php("calls", &past, "128M") {
        assert_eq!(got, format!("{}\n", limit + 100));
    }
}

#[test]
fn a_very_long_chain_is_compared_natively_only() {
    // A smaller limit, for a chain that is quick to build and compare.
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
class N { constructor(public int v, public N? next) {} }
function chain(int size): N {
  mutable N at = new N(0, null);
  for (int i in 1..size) { at = new N(i, at); }
  return at;
}
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("{chain(3000) == chain(3000)}"); }
"#;
    assert_eq!(cmd_run(src).unwrap(), "true\n");
    assert_eq!(cmd_treewalk(src).unwrap(), "true\n");
    if let Some(got) = php("chain-128", src, "128M") {
        assert_eq!(got, "true\n");
    }
    if let Some(got) = php("chain-8", src, "8M") {
        assert!(got.contains("Allowed memory size"), "{got}");
    }
}
