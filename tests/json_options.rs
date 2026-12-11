//! DEC-657 — `Json.stringifyWith(value, JsonOptions)` pinned to LITERAL output on every leg (VM,
//! `--no-jit`, tree-walker, transpiled PHP). The differential only checks that the legs agree, so a
//! flipped default in the `JsonOptions` prelude would flip all of them together and still pass; the
//! expected text below is PHP `json_encode`'s output for the same flags (8.6 and 8.5, probed
//! 2026-12-10).
//!
//! The program calls `stringifyWith` and nothing else from `Core.Json`'s encoder, so the PHP leg also
//! proves the native gates the shared walker (`__phorj_json_encode`) by itself. The U+2028 case was
//! put here because `phg format` then wrote a `\u{..}` escape back as the raw character; it no longer
//! does (FORMAT-UNESCAPES-STRING-ESCAPES, closed 2026-12-10), and the case stays here beside the
//! option pairs it checks.

use std::fs;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// The PHP oracle (`PHORJ_PHP`, else `php`), or `None` to skip the PHP leg under `PHORJ_SKIP_PHP=1`
/// or when none is found (which fails instead under `PHORJ_REQUIRE_PHP=1`).
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .args(["-n", "-r", "echo 1;"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!(
            "SKIP json options php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it"
        );
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        return None;
    }
    Some(cand)
}

const SRC: &str = r#"package Main;
import Core.Output;
import Core.Json;
import Core.Json.JsonOptions;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Json v = new Json.Object(["k/\u{e9}" => new Json.Array([new Json.String("a/b \u{e9} \u{1f600} \u{2028}x\u{2029} \u{1}")])]);
    Output.printLine(Json.stringifyWith(v, new JsonOptions()));
    Output.printLine(Json.stringifyWith(v, new JsonOptions(escapeUnicode: false)));
    Output.printLine(Json.stringifyWith(v, new JsonOptions(escapeSlashes: false)));
    Output.printLine(Json.stringifyWith(v, new JsonOptions(escapeUnicode: false, escapeSlashes: false)));
}
"#;

const EXPECTED: &str = concat!(
    "{\"k\\/\\u00e9\":[\"a\\/b \\u00e9 \\ud83d\\ude00 \\u2028x\\u2029 \\u0001\"]}\n",
    "{\"k\\/é\":[\"a\\/b é 😀 \\u2028x\\u2029 \\u0001\"]}\n",
    "{\"k/\\u00e9\":[\"a/b \\u00e9 \\ud83d\\ude00 \\u2028x\\u2029 \\u0001\"]}\n",
    "{\"k/é\":[\"a/b é 😀 \\u2028x\\u2029 \\u0001\"]}\n",
);

fn out(argv: &[&str]) -> String {
    let o = Command::new(argv[0]).args(&argv[1..]).output().unwrap();
    assert!(
        o.status.success(),
        "{argv:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn stringify_with_matches_php_json_encode_flags_on_every_leg() {
    let dir = std::env::temp_dir().join(format!("phorj-json-options-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    fs::write(&file, SRC).unwrap();
    let f = file.to_str().unwrap();
    assert_eq!(out(&[BIN, "run", f]), EXPECTED, "vm");
    assert_eq!(out(&[BIN, "run", "--no-jit", f]), EXPECTED, "no-jit");
    assert_eq!(
        out(&[BIN, "run", "--tree-walker", f]),
        EXPECTED,
        "tree-walker"
    );
    let code = phorj::cli::cmd_transpile(SRC).expect("transpiles");
    assert!(
        code.contains("function __phorj_json_encode_with("),
        "{code}"
    );
    if let Some(php) = php_bin() {
        let php_file = dir.join("prog.php");
        fs::write(&php_file, code).unwrap();
        assert_eq!(
            out(&[&php, "-n", php_file.to_str().unwrap()]),
            EXPECTED,
            "php"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

/// `phg check` on a program whose imports and body are given; returns (success, stderr).
fn check(imports: &str, body: &str, tag: &str) -> (bool, String) {
    let src = format!(
        "package Main;\nimport Core.Output;\n{imports}import Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{body}}}\n"
    );
    let dir = std::env::temp_dir().join(format!("phorj-json-gate-{tag}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    fs::write(&file, src).unwrap();
    let o = Command::new(BIN)
        .args(["check", file.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    (o.status.success(), text)
}

/// `JsonOptions` is reached only through an import, like every injected type ("nothing in the
/// wind"): the member import or the module qualifier names it, bare it is refused, an unknown member
/// of `Core.Json` is still unknown, and the member import alone does not bring in the module's natives.
#[test]
fn json_options_is_reached_only_through_its_import() {
    let call = "    Output.printLine(Json.stringifyWith(new Json.Null(), new JsonOptions()));\n";
    let (ok, err) = check("import Core.Json;\n", call, "bare");
    assert!(!ok && err.contains("E-INJECTED-TYPE-BARE"), "{err}");

    let (ok, err) = check(
        "import Core.Json;\nimport Core.Json.JsonOptions;\n",
        call,
        "member",
    );
    assert!(ok, "{err}");

    let qualified =
        "    Output.printLine(Json.stringifyWith(new Json.Null(), new Json.JsonOptions()));\n";
    let (ok, err) = check("import Core.Json;\n", qualified, "qualified");
    assert!(ok, "{err}");

    let (ok, err) = check(
        "import Core.Json;\nimport Core.Json.Nope;\n",
        "    Nope n = new Nope();\n    Output.printLine(Json.stringify(new Json.Null()));\n",
        "unknown",
    );
    assert!(!ok && err.contains("E-IMPORT-UNKNOWN"), "{err}");

    let (ok, err) = check(
        "import Core.Json.JsonOptions;\n",
        "    JsonOptions o = new JsonOptions();\n    Output.printLine(Json.stringifyWith(new Json.Null(), o));\n",
        "member-only",
    );
    assert!(!ok && err.contains("stringifyWith"), "{err}");

    let (ok, err) = check(
        "import Core.Json.JsonOptions;\n",
        "    JsonOptions o = new JsonOptions();\n    Output.printLine(\"{o.escapeSlashes}\");\n",
        "member-alone",
    );
    assert!(ok, "{err}");
}
