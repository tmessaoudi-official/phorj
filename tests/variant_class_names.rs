//! A bare `new X(…)` where a class `X` and an enum variant `X` both exist (VARIANT-SHADOWS-CLASS).
//!
//! Two cases have only one valid reading, so they must construct the class on every leg:
//!   * the variant belongs to an INJECTED enum (`Core.Result`'s `Success`): a bare injected variant is
//!     never valid (`E-INJECTED-VARIANT-BARE`, nothing in the wind), so it cannot take the name over;
//!   * the call is inside a prelude (Core.Time's own `new OffsetDateTime(…)`) and the variant is the
//!     user's: a prelude never sees the user's names.
//!
//! A user variant and a user class of one package sharing a name are refused at the declarations
//! (DEC-737, `src/cli/tests/class_variant_clash.rs`); the last test here holds every entry point to that.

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

/// The class-first fallback is sound only if every variant the checker resolves reaches the backends
/// qualified. A qualified variant in each position a program can construct one, beside classes named
/// `Success` and `None`, must still build the variant; `EntryKind.Cli` beside a class `Cli` reads one in
/// an attribute argument (a member access, not a construction).
#[test]
fn a_qualified_variant_beside_a_same_named_class_stays_the_variant_everywhere() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Result;
import Core.Option;
import Core.List;
import Core.String;

class Success { constructor(public int x) {} }
class None { constructor(public int x) {} }
class Cli { constructor(public int x) {} }

function show(Result<int, string> r): string {
  return match (r) {
    Result.Success(v) => "variant {v}",
    Result.Failure(e) => "failure {e}",
  };
}

function opt(Option<int> o): string {
  return match (o) {
    Option.Some(v) => "some {v}",
    Option.None() => "variant none",
  };
}

class Holder {
  Result<int, string> field = new Result.Success(11);
  static Result<int, string> shared = new Result.Success(12);
  function method(): string {
    return show(new Result.Success(13));
  }
}

class BoomError implements Error {
  constructor(public string message) {}
}

function boom(): void throws BoomError {
  throw new BoomError("x");
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine(opt(new Option.None()));
  Holder h = new Holder();
  Output.printLine(show(h.field));
  Output.printLine(show(Holder.shared));
  Output.printLine(h.method());
  Output.printLine("{show(new Result.Success(14))}");
  List<string> xs = [1, 2].map(function(int i): string => show(new Result.Success(14 + i)));
  Output.printLine(String.join(xs, " "));
  try {
    boom();
  } catch (BoomError e) {
    Output.printLine(show(new Result.Success(17)));
  }
  Success s = new Success(18);
  Output.printLine("class {s.x} {new None(19).x} {new Cli(20).x}");
}
"#;
    agree(
        src,
        "variant none\nvariant 11\nvariant 12\nvariant 13\nvariant 14\nvariant 15 variant 16\nvariant 17\nclass 18 19 20\n",
    );
}

/// A default parameter is spliced into each call that omits it; the splice must stay the variant. The
/// variant is named like an injected class (`Core.Time`'s `Duration`): a user class of the variant's
/// name is refused since DEC-737, an injected one is not, and the backends try the class first.
#[test]
fn a_variant_default_beside_a_same_named_class_stays_the_variant() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Time;

enum Shape { Duration(), Line(int n) }

function name(Shape s = new Shape.Duration()): string {
  return match (s) {
    Shape.Duration() => "variant point",
    Shape.Line(n) => "line {n}",
  };
}

class Namer {
  function name(Shape s = new Shape.Duration()): string {
    return "method " + name(s);
  }
}

class Holder {
  constructor(public Shape s = new Shape.Duration()) {}
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine(name());
  Output.printLine(name(new Shape.Line(2)));
  Shape s = new Shape.Duration();
  Output.printLine(name(s));
  Output.printLine(new Namer().name());
  Output.printLine("held " + name(new Holder().s));
}
"#;
    agree(
        src,
        "variant point\nline 2\nvariant point\nmethod variant point\nheld variant point\n",
    );
}

/// A user variant and a user class sharing a name, constructed bare from user code: refused by every
/// entry point since DEC-737 (before, all three engines built the variant).
#[test]
fn a_user_variant_and_a_user_class_sharing_a_name_are_refused() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;

enum Shape { Point(int n), Line(int n) }
class Point { constructor(public int x) {} }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Shape s = new Point(3);
  match (s) {
    Shape.Point(n) => Output.printLine("variant {n}"),
    Shape.Line(n) => Output.printLine("line {n}"),
  };
}
"#;
    for (leg, res) in [
        ("run", cmd_run(src)),
        ("tree-walker", cmd_treewalk(src)),
        ("transpile", cmd_transpile(src)),
    ] {
        let err = res.expect_err(leg);
        assert!(err.contains("E-VARIANT-AMBIGUOUS"), "{leg}: got:\n{err}");
    }
}
