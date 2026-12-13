//! A bare `new X(…)` where a class `X` and an enum variant `X` both exist (VARIANT-SHADOWS-CLASS).
//!
//! Two cases have only one valid reading, so they must construct the class on every leg:
//!   * the variant belongs to an INJECTED enum (`Core.Result`'s `Success`): a bare injected variant is
//!     never valid (`E-INJECTED-VARIANT-BARE`, nothing in the wind), so it cannot take the name over;
//!   * the call is inside a prelude (Core.Time's own `new OffsetDateTime(…)`) and the variant is the
//!     user's: a prelude never sees the user's names.
//!
//! A user variant and a user class sharing a name, called from user code, is not decided here.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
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

/// A fresh directory per call: `cargo test` runs tests as threads of one process.
fn php_out(php: &str, src: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("phorj-vcn-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.php");
    std::fs::write(&file, cmd_transpile(src).expect("program transpiles")).unwrap();
    let out = Command::new(php).arg(&file).output().expect("php runs");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn agree(src: &str, expected: &str) {
    assert_eq!(
        cmd_treewalk(src).expect("tree-walker runs"),
        expected,
        "tree-walker"
    );
    assert_eq!(cmd_run(src).expect("vm runs"), expected, "vm");
    if let Some(php) = php_bin() {
        assert_eq!(php_out(&php, src), expected, "php");
    }
}

#[test]
fn a_user_class_named_like_an_injected_variant_is_constructed() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Result;

class Success { constructor(public int x) {} }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Success s = new Success(3);
  Result<int, string> r = new Result.Success(4);
  Output.printLine("{s.x}");
  match (r) {
    Result.Success(v) => Output.printLine("ok {v}"),
    Result.Failure(e) => Output.printLine("no {e}"),
  };
}
"#;
    agree(src, "3\nok 4\n");
}

#[test]
fn a_user_variant_named_like_a_prelude_class_leaves_the_prelude_alone() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Time;
import Core.Time.Instant;
import Core.Time.Zone;
import Core.Time.Duration;
import Core.Time.ZoneError;

enum Stamp { OffsetDateTime(string text), Missing() }

function show(Stamp s): string {
  return match (s) {
    Stamp.OffsetDateTime(t) => t,
    Stamp.Missing() => "-",
  };
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  try {
    Stamp s = new Stamp.OffsetDateTime(Instant.ofEpochSeconds(0).at(Zone.fixed(Duration.hours(0))).toIso());
    Output.printLine(show(s));
  } catch (ZoneError e) { Output.printLine("ZoneError"); }
  Output.printLine(show(new Stamp.Missing()));
}
"#;
    agree(src, "1970-01-01T00:00:00+00:00\n-\n");
}
