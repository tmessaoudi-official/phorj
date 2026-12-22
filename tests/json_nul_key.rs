//! `Json.parse` of an object key that starts with a NUL byte. PHP's `json_decode` into objects
//! refuses such a key (`JSON_ERROR_INVALID_PROPERTY_NAME`), so the PHP leg refused what the
//! native legs parse. The expected text is pinned literally on every leg (VM,
//! `--no-jit`, tree-walker, transpiled PHP), so the legs must agree on the RIGHT output, not only
//! with each other. The cases also cover the key rewrite itself: a key holding an escaped quote and
//! a colon, a string VALUE shaped like a key, nesting, an empty key, a key that already starts with
//! the rewrite's prefix letter, and malformed documents (the same error everywhere).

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
            "SKIP json nul-key php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it"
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
import Core.Result;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function show(string doc): void {
    Output.printLine(match (Json.parse(String.replace(String.replace(doc, "(", "\{"), ")", "\}"))) {
        Result.Success(j) => Json.stringify(j),
        Result.Failure(e) => e.message
    });
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    show("(\"\\u0000a\":1,\"b\":2)");
    show("(\"x\":(\"\\u0000\":[(\"\\u0000z\":null)]))");
    show("(\"q\\\"u:o\":\"\\\"v\\\":\",\"\\u0000\":\"w\")");
    show("(\"\":1,\"\\u0000\":2)");
    show("(\"kk\":1,\"\\u0000k\":2)");
    show("(\"\\u0000a\":1,)");
    show("(\"\\u0000a\" 1)");
    show("[\"\\u0000x\",(\"\\u0000y\":true)]");
    show("(\"\\u0000\":[\"a\", \":\"])");
    show("(\"\\u0000\":[\"a\",\":\"],\"b\":1)");
    show("(\"\\u0000\":\"x\\\\\",\"y\":\" : \")");
    var lines = Json.parseLines(String.replace("(\"\\u0000a\":1)\n[2]", "(", "\{") |> String.replace(%, ")", "\}"));
    Output.printLine(match (lines) { Result.Success(xs) => Json.stringifyLines(xs), Result.Failure(e) => e.message });
}
"#;

const EXPECTED: &str = concat!(
    "{\"\\u0000a\":1,\"b\":2}\n",
    "{\"x\":{\"\\u0000\":[{\"\\u0000z\":null}]}}\n",
    "{\"q\\\"u:o\":\"\\\"v\\\":\",\"\\u0000\":\"w\"}\n",
    "{\"\":1,\"\\u0000\":2}\n",
    "{\"kk\":1,\"\\u0000k\":2}\n",
    "byte 13: expected a string key\n",
    "byte 11: expected `:`\n",
    "[\"\\u0000x\",{\"\\u0000y\":true}]\n",
    "{\"\\u0000\":[\"a\",\":\"]}\n",
    "{\"\\u0000\":[\"a\",\":\"],\"b\":1}\n",
    "{\"\\u0000\":\"x\\\\\",\"y\":\" : \"}\n",
    "{\"\\u0000a\":1}\n[2]\n",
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
fn a_nul_leading_object_key_parses_on_every_leg() {
    let dir = std::env::temp_dir().join(format!("phorj-json-nul-key-{}", std::process::id()));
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
