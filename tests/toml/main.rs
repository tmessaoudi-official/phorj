//! R9 (DEC-709, DEC-729..736) — `Core.Toml`: TOML 1.0 parse and render, one Phorj prelude
//! (`src/native/toml_prelude/`). Design: `docs/specs/2026-12-12-toml.md`.
//!
//! The oracle is the toml-test suite's TOML 1.0.0 list (`tests/fixtures/toml-test/`, MIT, from the
//! crates.io package `toml-test-data` 2.14.1): every valid case must parse to its expected JSON and
//! every invalid one must be refused, identically on the tree-walker, the VM and the transpiled PHP.
//! Python's `tomllib`, which the ported application reads `lab.toml` with, agrees with all 709 cases.

mod hand;
mod json;
mod patch;
mod patch_hand;
mod patch_kit;
mod render;
mod render_kit;

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.String;
import Core.Bytes;
import Core.List;
import Core.Map;
import Core.Json;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.Toml;
import Core.Toml.TomlValue;
import Core.Toml.TomlError;

function tag(string t, string v): Json {
  return new Json.Object(new Map<string, Json>().set("type", new Json.String(t)).set("value", new Json.String(v)));
}

function table(Map<string, TomlValue> m): Json {
  mutable Map<string, Json> out = new Map<string, Json>();
  for (string k in m.keys()) {
    out = out.set(k, tagged(m.get(k) ?? new TomlValue.Bool(false)));
  }
  return new Json.Object(out);
}

// A value in toml-test's tagged JSON form; an offset date-time shows the text it was written with.
function tagged(TomlValue v): Json {
  return match (v) {
    TomlValue.String(s) => tag("string", s),
    TomlValue.Int(i) => tag("integer", "{i}"),
    TomlValue.Float(f) => tag("float", "{f}"),
    TomlValue.Bool(b) => tag("bool", match (b) { true => "true", default => "false" }),
    TomlValue.OffsetDateTime(o, t) => tag("datetime", t ?? o.toIso()),
    TomlValue.LocalDateTime(t) => tag("datetime-local", t),
    TomlValue.LocalDate(d) => tag("date-local", d.toString()),
    TomlValue.LocalTime(t) => tag("time-local", t),
    TomlValue.Array(xs) => new Json.Array(xs.map(function(TomlValue x): Json => tagged(x))),
    TomlValue.Table(m) => table(m),
  };
}

// Parses `text` and prints the tagged value or the error, as `report` does for a file.
function attempt(string text): void {
  try {
    TomlValue v = Toml.parse(text);
    Output.printLine("OK " + Json.stringify(tagged(v)));
  } catch (TomlError e) {
    Output.printLine("ERR " + e.message);
  }
}

function show(int ms, int offset, string text): string { return "{ms} {offset} {text}"; }

function stampOf(TomlValue v): string {
  return match (v) {
    TomlValue.OffsetDateTime(o, t) => show(o.toInstant().epochMilliseconds(), o.offset().toMilliseconds(), t ?? ""),
    default => "not an offset date-time",
  };
}

// The instant and offset an offset date-time holds (the tagged form shows only its text).
function printStamp(string text): void {
  try {
    TomlValue v = Toml.parse("d = " + text);
    Output.printLine(match (v) {
      TomlValue.Table(m) => stampOf(m.get("d") ?? new TomlValue.Bool(false)),
      default => "not a table",
    });
  } catch (TomlError e) {
    Output.printLine("ERR " + e.message);
  }
}

function report(string path): void {
  Output.printLine("CASE {path}");
  try {
    bytes b = FileSystem.readBytes(path);
    if (var text = Bytes.toString(b)) {
      try {
        TomlValue v = Toml.parse(text);
        Output.printLine("OK " + Json.stringify(tagged(v)));
      } catch (TomlError e) {
        Output.printLine("ERR " + e.message);
      }
    } else {
      Output.printLine("DECODE-NULL");
    }
  } catch (FileSystemError e) {
    Output.printLine("READ-ERROR");
  }
}
"#;

fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/toml-test")
}

/// The `.toml` cases of the 1.0.0 list, relative to the suite root (`valid/…`, `invalid/…`).
fn cases() -> Vec<String> {
    std::fs::read_to_string(suite().join("files-toml-1.0.0"))
        .expect("the vendored list")
        .lines()
        .map(str::trim)
        .filter(|l| l.ends_with(".toml"))
        .map(String::from)
        .collect()
}

fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("phorj-toml-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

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

fn php_out(php: &str, src: &str) -> String {
    let dir = scratch("php");
    let file = dir.join("prog.php");
    std::fs::write(&file, cmd_transpile(src).expect("program transpiles")).unwrap();
    let out = Command::new(php).arg(&file).output().expect("php runs");
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Runs `body` (statements of `main`) on the three legs; the output must be the same on each.
fn three_legs(body: &str) -> String {
    three_legs_with("", "", body)
}

/// As [`three_legs`], with more `imports` and more top-level functions (`extra`).
fn three_legs_with(imports: &str, extra: &str, body: &str) -> String {
    let with_imports = format!("{imports}import Core.Toml;");
    let head = HEAD.replacen("import Core.Toml;", &with_imports, 1);
    let src = format!(
        "{head}{extra}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n"
    );
    let tree = cmd_treewalk(&src).unwrap_or_else(|e| panic!("tree-walker: {e}"));
    let vm = cmd_run(&src).unwrap_or_else(|e| panic!("vm: {e}"));
    first_difference(&tree, &vm, "vm");
    if let Some(php) = php_bin() {
        first_difference(&tree, &php_out(&php, &src), "php");
    }
    tree
}

fn first_difference(tree: &str, other: &str, leg: &str) {
    if tree == other {
        return;
    }
    let (t, o): (Vec<_>, Vec<_>) = (tree.lines().collect(), other.lines().collect());
    let i = t
        .iter()
        .zip(&o)
        .position(|(a, b)| a != b)
        .unwrap_or(t.len().min(o.len()));
    panic!(
        "{leg} differs from the tree-walker at line {}:\n  tree-walker: {:?}\n  {leg}: {:?}",
        i + 1,
        t.get(i),
        o.get(i)
    );
}

/// Runs every case, `per` to a program, and returns each case's result line (`OK <json>`,
/// `ERR <message>`, `DECODE-NULL`).
fn results(names: &[String], per: usize) -> BTreeMap<String, String> {
    let root = suite();
    let mut out = BTreeMap::new();
    for chunk in names.chunks(per) {
        let body: String = chunk
            .iter()
            .map(|n| format!("report(\"{}\");\n", root.join(n).display()))
            .collect();
        let text = three_legs(&body);
        let mut lines = text.lines();
        for n in chunk {
            let head = lines.next().unwrap_or_default();
            assert_eq!(head, format!("CASE {}", root.join(n).display()));
            out.insert(n.clone(), lines.next().unwrap_or_default().to_string());
        }
    }
    out
}

fn is_error_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("ERR line ") else {
        return false;
    };
    let mut parts = rest.splitn(2, ", column ");
    let line_no = parts.next().unwrap_or_default();
    let col = parts.next().unwrap_or_default();
    let (col_no, what) = col.split_once(": ").unwrap_or_default();
    [line_no, col_no]
        .iter()
        .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && !what.is_empty()
}

#[test]
fn the_toml_test_suite_reads_alike_on_every_leg() {
    let names = cases();
    assert_eq!(
        names.len(),
        709,
        "the TOML 1.0.0 list: 208 valid, 501 invalid"
    );
    let got = results(&names, 60);
    let mut failures = Vec::new();
    for n in &names {
        let line = &got[n];
        let bytes = std::fs::read(suite().join(n)).unwrap();
        let utf8 = std::str::from_utf8(&bytes).is_ok();
        if n.starts_with("valid/") {
            let expected =
                std::fs::read_to_string(suite().join(n.replace(".toml", ".json"))).unwrap();
            let expected = json::parse(&expected).expect("expected JSON parses");
            match line.strip_prefix("OK ") {
                Some(j) => match json::parse(j) {
                    Ok(actual) => {
                        if let Err(e) = json::same(&actual, &expected, "") {
                            failures.push(format!("{n}: {e}"));
                        }
                    }
                    Err(e) => failures.push(format!("{n}: output is not JSON ({e}): {j}")),
                },
                None => failures.push(format!("{n}: {line}")),
            }
        } else if !utf8 {
            if line != "DECODE-NULL" {
                failures.push(format!("{n}: not UTF-8, yet {line}"));
            }
        } else if !is_error_line(line) {
            failures.push(format!("{n}: accepted or badly reported: {line}"));
        }
    }
    let count = |p: &str| got.values().filter(|l| l.starts_with(p)).count();
    assert_eq!(
        (count("OK "), count("DECODE-NULL"), count("ERR ")),
        (208, 9, 492),
        "every case ran: 208 read, 9 refused at the UTF-8 boundary, 492 refused by the reader"
    );
    let shown: Vec<_> = failures.iter().take(40).collect();
    assert!(
        failures.is_empty(),
        "{} of 709 cases fail:\n{}",
        failures.len(),
        shown.iter().map(|f| format!("  {f}\n")).collect::<String>()
    );
}
