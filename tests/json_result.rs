//! `Json.parse`, `Json.parseLines` and a request's `body.json()` return a `Result` whose `JsonError`
//! says where the text went wrong (DEC-503). PHP names no byte offset and words its messages
//! differently per release, so the PHP leg scans the text itself: the legs are compared over every
//! one-character edit of a document, and a few answers are pinned literally.

use std::fs;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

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
        eprintln!("SKIP json result php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        return None;
    }
    Some(cand)
}

fn out(argv: &[&str]) -> String {
    let o = Command::new(argv[0]).args(&argv[1..]).output().unwrap();
    assert!(
        o.status.success(),
        "{argv:?}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// The stdout of `src`, the same on every leg.
fn every_leg(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("phorj-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    fs::write(&file, src).unwrap();
    let f = file.to_str().unwrap();
    let vm = out(&[BIN, "run", f]);
    assert_eq!(out(&[BIN, "run", "--no-jit", f]), vm, "no-jit");
    assert_eq!(out(&[BIN, "run", "--tree-walker", f]), vm, "tree-walker");
    let code = phorj::cli::cmd_transpile(src).expect("transpiles");
    if let Some(php) = php_bin() {
        let php_file = dir.join("prog.php");
        fs::write(&php_file, code).unwrap();
        let strict = ["-n", "-d", "error_reporting=-1", "-d", "display_errors=1"];
        let mut argv = vec![php.as_str()];
        argv.extend(strict);
        argv.push(php_file.to_str().unwrap());
        assert_eq!(out(&argv), vm, "php");
    }
    let _ = fs::remove_dir_all(&dir);
    vm
}

const HEAD: &str = r#"package Main;
import Core.Output;
import Core.Json;
import Core.Result;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
"#;

/// `text` as a Phorj string literal.
fn literal(text: &str) -> String {
    let mut s = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' | '{' | '}' => s.extend(['\\', c]),
            '\0'..='\u{1f}' => s.push_str(&format!("\\u{{{:x}}}", c as u32)),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}

#[test]
fn every_edit_of_a_document_gives_one_answer_on_every_leg() {
    let doc = "{\"é\\n\": [1, -2.5e+3, true, null], \"\": {\"\\ud83d\\ude00\": \"\\/x\"}}";
    let mut docs: Vec<String> = vec![String::new(), "[".repeat(512), "[".repeat(511)];
    for (i, w) in doc.char_indices() {
        docs.push(doc[..i].to_string());
        let rest = &doc[i + w.len_utf8()..];
        docs.push(format!("{}{rest}", &doc[..i]));
        for c in "\"\\[]{}:,0-.ex \u{1}é".chars() {
            docs.push(format!("{}{c}{rest}", &doc[..i]));
        }
    }
    let list: Vec<String> = docs.iter().map(|d| literal(d)).collect();
    let src = format!(
        "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
         mutable int at = 0;\n\
         for (string doc in [{}]) {{\n\
         string got = match (Json.parse(doc)) {{\n\
         Result.Success(j) => Json.stringify(j),\n\
         Result.Failure(e) => \"{{e.offset ?? -1}} | {{e.reason}} | {{e.message}}\"\n\
         }};\n\
         Output.printLine(\"{{at}} {{got}}\");\n\
         at = at + 1;\n\
         }}\n}}\n",
        list.join(",\n")
    );
    let got = every_leg("json-edits", &src);
    let lines: Vec<&str> = got.lines().collect();
    assert_eq!(lines.len(), docs.len());
    assert_eq!(
        lines[0],
        "0 0 | unexpected end of input | byte 0: unexpected end of input"
    );
    assert_eq!(
        lines[1],
        "1 511 | nested deeper than 511 levels | byte 511: nested deeper than 511 levels"
    );
    assert_eq!(
        lines[2],
        "2 511 | unexpected end of input | byte 511: unexpected end of input"
    );
    // Both answers occur, so the comparison is not over one constant text.
    let failed = lines.iter().filter(|l| l.contains("| byte ")).count();
    assert!(
        failed > 300 && lines.len() - failed > 100,
        "{failed} failed of {}",
        lines.len()
    );
}

#[test]
fn null_the_value_and_a_malformed_text_are_two_answers() {
    let src = format!(
        "{HEAD}import Core.Json.JsonError;\n{}",
        r#"
function first(string text): Result<Json, JsonError> { return Json.parse(text); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(match (first("null")) { Result.Success(Json.Null()) => "null", Result.Success(_) => "?", Result.Failure(e) => e.message });
    Output.printLine(match (first("nul")) { Result.Success(_) => "?", Result.Failure(e) => e.message });
    Output.printLine(match (Json.parseLines("1\n \t[2 3]\n4")) { Result.Success(_) => "?", Result.Failure(e) => e.message });
    Output.printLine(match (Json.parseLines(" 1 \n\n[2]\r\n")) { Result.Success(xs) => Json.stringifyLines(xs), Result.Failure(e) => e.message });
    try { throw match (first("[")) { Result.Success(_) => new JsonError("none", "none"), Result.Failure(e) => e }; }
    catch (JsonError e) { Output.printLine("thrown: {e.message}"); }
}
"#
    );
    assert_eq!(
        every_leg("json-null", &src),
        "null\nbyte 0: expected a value\nbyte 7: expected `,` or `]`\n1\n[2]\n\
         thrown: byte 1: unexpected end of input\n"
    );
}

#[test]
fn a_request_body_gives_the_same_error_and_reads_once() {
    let src = r#"package Main;
import Core.Output;
import Core.Http;
import Core.Http.Request;
import Core.Json;
import Core.Result;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function show(bytes body): void {
    Request r = Request.fake("POST", "/").withBody(body);
    discard r.body.json();
    Output.printLine(match (r.body.json()) { Result.Success(j) => Json.stringify(j), Result.Failure(e) => e.message });
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    show(b"[1]");
    show(b"");
    show(b"[1");
    show(b"\"\xc3\xa9\xe2\x82\"");
    show(b"\xff");
    show(b"ab\xed\xa0\x80");
    show(b"\xf0\x9f\x98\x80\xf4\x90\x80\x80");
}
"#;
    assert_eq!(
        every_leg("json-body", src),
        "[1]\nbyte 0: unexpected end of input\nbyte 2: unexpected end of input\n\
         byte 3: invalid UTF-8\nbyte 0: invalid UTF-8\nbyte 2: invalid UTF-8\nbyte 4: invalid UTF-8\n"
    );
}

#[test]
fn a_fallback_written_for_the_old_null_no_longer_checks() {
    for (use_, want) in [
        (
            "discard Json.parse(\"1\") ?? new Json.Null();",
            "must be optional",
        ),
        ("if (var j = Json.parse(\"1\")) { discard j; }", "optional"),
    ] {
        let src = format!(
            "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {use_} Output.printLine(\"\"); discard Result.isSuccess(Json.parse(\"1\")); }}"
        );
        let err = phorj::cli::cmd_check(&src).expect_err("refused");
        assert!(
            err.contains(want) && err.contains("Result<Json, JsonError>"),
            "{err}"
        );
    }
}
