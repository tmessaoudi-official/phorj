//! The arguments a native refuses, and the ones at the edge it accepts, on every leg: the VM with and
//! without the JIT, the tree-walker, and the transpiled PHP. A refusal must be a fault with the same
//! message and the same output before it.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_phg");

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

fn scratch() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("phorj-bounds-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn feed(mut cmd: Command, stdin: &[u8]) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

/// `main`'s statements `body` run on each leg with `stdin`: (leg, stdout, exited zero, stderr).
/// `decls` holds the imports and top-level declarations.
fn legs(decls: &str, body: &str, stdin: &[u8]) -> Vec<(&'static str, Vec<u8>, bool, String)> {
    let dir = scratch();
    let file = dir.join("prog.phg");
    std::fs::write(
        &file,
        format!(
            "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\n\
             import Core.Runtime.EntryKind;\n{decls}\n#[Entry(kind: EntryKind.Cli)]\n\
             function main(): void {{\n{body}\n}}\n"
        ),
    )
    .expect("write program");
    let mut out = Vec::new();
    for (name, flag) in [
        ("vm", None),
        ("no-jit", Some("--no-jit")),
        ("tree-walker", Some("--tree-walker")),
    ] {
        let mut cmd = Command::new(BIN);
        cmd.arg("run").args(flag).arg(&file);
        let o = feed(cmd, stdin);
        out.push((name, o.stdout, o.status.success(), o.stderr));
    }
    if let Some(php) = php_bin() {
        let t = Command::new(BIN)
            .arg("transpile")
            .arg(&file)
            .output()
            .expect("transpile");
        assert!(
            t.status.success(),
            "transpile: {}",
            String::from_utf8_lossy(&t.stderr)
        );
        let prog = dir.join("prog.php");
        std::fs::write(&prog, t.stdout).expect("write php");
        let mut cmd = Command::new(&php);
        // Warnings and notices go to stdout, where they would differ from the native output. The Debian
        // builds load bcmath as an extension; the toolchain image has it built in and warns on stderr.
        cmd.args(["-n", "-d", "display_errors=1", "-d", "error_reporting=-1"]);
        if php.contains("/usr/bin/") {
            cmd.args(["-d", "extension=bcmath"]);
        }
        cmd.arg(&prog);
        let o = feed(cmd, stdin);
        out.push(("php", o.stdout, o.status.success(), o.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
    out.into_iter()
        .map(|(n, o, ok, e)| (n, o, ok, String::from_utf8_lossy(&e).into_owned()))
        .collect()
}

/// Every leg prints exactly `expected` and succeeds.
fn prints_with(decls: &str, body: &str, stdin: &[u8], expected: &str) {
    for (leg, stdout, ok, stderr) in legs(decls, body, stdin) {
        let stdout = String::from_utf8_lossy(&stdout).into_owned();
        assert!(ok, "{leg} failed for:\n{body}\n{stdout}\n{stderr}");
        assert_eq!(stdout, expected, "{leg} for:\n{body}");
    }
}

fn prints(decls: &str, body: &str, expected: &str) {
    prints_with(decls, body, b"", expected);
}

/// Every leg prints `before`, then faults with `why` (PHP shows its fatal on stdout).
fn faults(decls: &str, body: &str, before: &str, why: &str) {
    for (leg, stdout, ok, stderr) in legs(decls, body, b"") {
        let stdout = String::from_utf8_lossy(&stdout).into_owned();
        assert!(!ok, "{leg} did not fault for:\n{body}\n{stdout}");
        let printed = if leg == "php" {
            assert!(stdout.starts_with(before), "{leg}: {stdout}");
            &stdout[before.len()..]
        } else {
            assert_eq!(stdout, before, "{leg} for:\n{body}\n{stderr}");
            &stderr
        };
        assert!(printed.contains(why), "{leg}: want `{why}` in:\n{printed}");
        assert!(!printed.contains("panicked"), "{leg}: {printed}");
        assert!(
            leg != "php" || !(printed.contains("Notice") || printed.contains("Warning")),
            "php: {printed}"
        );
    }
}

#[test]
fn a_computed_float_precision_above_53_faults_on_every_leg() {
    // The spec is computed, so the checker cannot see it (DEC-787).
    let decls = "import Core.String;\nfunction spec(int n, string conv): string { return \"%.{n}{conv}\"; }";
    prints(
        decls,
        "for (string c in [\"f\", \"e\", \"G\"]) { Output.printLine(String.format(spec(53, c), [0.1])); }\n\
         Output.printLine(String.format(spec(99999, \"s\"), [\"ab\"]));",
        "0.10000000000000000555111512312578270211815834045410156\n\
         1.00000000000000005551115123125782702118158340454101562e-1\n\
         0.10000000000000000555111512312578270211815834045410156\n\
         ab\n",
    );
    for (conv, n) in [("f", "54"), ("e", "65536"), ("G", "2147483646")] {
        faults(
            decls,
            &format!(
                "Output.printLine(\"a\");\nOutput.printLine(String.format(spec({n}, \"{conv}\"), [0.1]));"
            ),
            "a\n",
            &format!("String.format: precision on `%{conv}` must be at most 53, found {n}"),
        );
    }
    for (spec, what) in [
        ("%.99999999999f", "precision"),
        ("%.2147483647f", "precision"),
        ("%99999999999d", "width"),
        ("%2147483647d", "width"),
    ] {
        faults(
            "import Core.String;\nfunction spec(string s): string { return s; }",
            &format!(
                "Output.printLine(\"a\");\nOutput.printLine(String.format(spec(\"{spec}\"), [1]));"
            ),
            "a\n",
            &format!("String.format: {what} must be between 0 and 2147483646"),
        );
    }
}

#[test]
fn a_derived_key_length_outside_its_range_faults_on_every_leg() {
    // DEC-781: PHP reads 0 as "the digest's full length".
    let decls = "import Core.Hash;\nimport Core.Encoding;";
    prints(
        decls,
        "Output.printLine(Encoding.hexEncode(Hash.pbkdf2(b\"password\", b\"salt\", 1, 1)));\n\
         Output.printLine(Encoding.hexEncode(Hash.hkdf(b\"ikm\", b\"salt\", b\"info\", 1)));",
        "12\nfe\n",
    );
    for n in ["0", "-1", "137438953441", "9223372036854775807"] {
        faults(
            decls,
            &format!("Output.printLine(\"a\");\nOutput.printLine(Encoding.hexEncode(Hash.pbkdf2(b\"pw\", b\"salt\", 1, {n})));"),
            "a\n",
            "Hash.pbkdf2: length must be 1..=137438953440",
        );
    }
    for n in ["0", "-1", "8161"] {
        faults(
            decls,
            &format!("Output.printLine(\"a\");\nOutput.printLine(Encoding.hexEncode(Hash.hkdf(b\"ikm\", b\"salt\", b\"info\", {n})));"),
            "a\n",
            "Hash.hkdf: length must be 1..=8160",
        );
    }
    faults(
        decls,
        "Output.printLine(\"a\");\nOutput.printLine(Encoding.hexEncode(Hash.hkdf(b\"\", b\"salt\", b\"info\", 16)));",
        "a\n",
        "Hash.hkdf: the key must not be empty",
    );
}

#[test]
fn a_decimal_scale_above_255_faults_on_every_leg() {
    let decls = "import Core.Decimal;\nimport Core.Decimal.RoundingMode;\nimport Core.String;";
    prints(
        decls,
        "Output.printLine(\"{String.length(\"{Decimal.divide(1d, 3d, 38, new RoundingMode.Down())}\")}\");\n\
         Output.printLine(\"{String.length(\"{Decimal.round(0d, 255, new RoundingMode.Down())}\")}\");\n\
         string z = \"0.{String.repeat(\"0\", 254)}1\";\n\
         Output.printLine(\"{(Decimal.of(z) ?? 7d) == 7d} {(Decimal.of(\"{z}0\") ?? 7d) == 7d}\");",
        "40\n257\nfalse true\n",
    );
    for call in [
        "Decimal.divide(0d, 3d, 256, new RoundingMode.Down())",
        "Decimal.round(0d, 256, new RoundingMode.HalfUp())",
        "Decimal.round(1.5d, 9223372036854775807, new RoundingMode.HalfUp())",
    ] {
        faults(
            decls,
            &format!("Output.printLine(\"{{String.length(\"a\")}}\");\nOutput.printLine(\"{{{call}}}\");"),
            "1\n",
            "decimal scale out of range",
        );
    }
    // A product adds the scales, a bare quotient may need more digits than its operands have.
    let tiny = "decimal t = Decimal.of(\"0.{String.repeat(\"0\", 199)}1\") ?? 0d;\n\
                Output.printLine(\"a\");\n";
    let one_import = "import Core.Decimal;\nimport Core.String;";
    let e30 = "1000000000000000000000000000000d";
    for op in ["t * t".to_string(), format!("t / {e30} / {e30}")] {
        faults(
            one_import,
            &format!("{tiny}decimal r = {op};\nOutput.printLine(\"{{r}}\");"),
            "a\n",
            "decimal overflow",
        );
    }
}

#[test]
fn a_character_set_matches_characters_on_every_leg() {
    // `é` is C3 A9 and `©` is C2 A9: read as bytes, the set holds half of `©` (DEC-786).
    prints(
        "import Core.String;",
        "for (string s in [\"a©b\", \"a©é1\", \"\", \"日本x\", \"plain-x\"]) {\n\
         for (string set in [\"é\", \"x1\", \"\", \"é日1\", \"本日\"]) {\n\
         Output.print(\"[{String.substringFromAny(s, set) ?? \"null\"}]{String.countLeadingIn(s, set)} \");\n}\n\
         Output.printLine(\"\");\n}\n\
         Output.printLine(\"{String.countLeadingIn(\"éé©\", \"é\")} {String.countLeadingIn(\"é1éa\", \"1é\")}\");",
        "[null]0 [null]0 [null]0 [null]0 [null]0 \n\
         [é1]0 [1]0 [null]0 [é1]0 [null]0 \n\
         [null]0 [null]0 [null]0 [null]0 [null]0 \n\
         [null]0 [x]0 [null]0 [日本x]1 [日本x]2 \n\
         [null]0 [x]0 [null]0 [null]0 [null]0 \n\
         2 3\n",
    );
}

#[test]
fn a_log_channel_configured_twice_faults_on_every_leg() {
    let decls = "import Core.Log;\nimport Core.Log.Level;\nimport Core.Log.LineFormatter;\n\
                 import Core.Log.StreamHandler;\nimport Core.Log.ChannelConfig;\nimport Core.Log.LogConfig;\n\
                 function on(string name): ChannelConfig {\n\
                 return new ChannelConfig(name, [new StreamHandler(\"stdout\", new Level.Debug(), new LineFormatter())]);\n}";
    prints(
        decls,
        "Log.configure(new LogConfig([on(\"app\"), on(\"App\"), on(\"1\")]));\nLog.channel(\"1\").info(\"x\");\nOutput.printLine(\"a\");",
        "[INFO] 1: x\na\n",
    );
    for name in ["app", "", "1"] {
        faults(
            decls,
            &format!(
                "Output.printLine(\"a\");\nLog.configure(new LogConfig([on(\"{name}\"), on(\"b\"), on(\"{name}\")]));"
            ),
            "a\n",
            &format!("Log.configure: channel `{name}` is configured twice"),
        );
    }
}

#[test]
fn a_date_parses_only_as_it_is_written() {
    // DEC-703: a field is exactly its digits, so every string that parses is one that is written back.
    let decls = "import Core.Time;\nimport Core.Time.Date;\nimport Core.Time.Instant;\n\
        function dateOf(string s): string { if (var x = Date.parse(s)) { return x.toString(); } return \"null\"; }\n\
        function instantOf(string s): string { if (var x = Instant.parse(s)) { return x.toIso(); } return \"null\"; }";
    let mut body = String::new();
    let mut want = String::new();
    for (text, reads) in [
        ("0000-01-01", true),
        ("9999-12-31", true),
        ("0400-02-29", true),
        ("10000-01-01", false),
        ("999999999999999999-01-01", false),
        ("2026-+2-05", false),
        ("2026-2-5", false),
        ("+026-02-05", false),
        ("-001-02-05", false),
        ("2026-02-05 ", false),
        ("2026/02/05", false),
        ("２026-02-05", false),
        ("2026-0é-05", false),
        ("", false),
    ] {
        body += &format!("Output.printLine(dateOf(\"{text}\"));\n");
        want += &format!("{}\n", if reads { text } else { "null" });
    }
    for (text, reads) in [
        ("0000-01-01T00:00:00Z", true),
        ("9999-12-31T23:59:59Z", true),
        ("1969-07-20T20:17:40Z", true),
        ("400000000-01-01T00:00:00Z", false),
        ("2026-02-05T1:02:03Z", false),
        ("2026-02-05T01:+2:03Z", false),
        ("2026-02-05T01:02:60Z", false),
        ("2026-02-05T24:00:00Z", false),
        ("2026-02-05T01:02:03ZZ", false),
        ("2026-02-05T01:02:03.5Z", false),
        ("2026-02-05 01:02:03Z", false),
        ("2026-02-05T01:02:03é", false),
        ("2026-02-05", false),
    ] {
        body += &format!("Output.printLine(instantOf(\"{text}\"));\n");
        want += &format!("{}\n", if reads { text } else { "null" });
    }
    body += "Output.printLine(instantOf(\"2026-02-05T01:02:03\"));";
    want += "2026-02-05T01:02:03Z\n";
    prints(decls, &body, &want);
}

#[test]
fn input_that_is_not_utf8_reads_as_the_replacement_character() {
    // Each maximal broken part is one U+FFFD (DEC-788): a stray byte, a cut character, a surrogate half.
    let input = b"a\n\xffb\r\n\xe2\x82\n\xf0\x9f\x98z\xc3\xa9\n\xed\xa0\x80\nend\xc3";
    let shown = "a\n\u{fffd}b\r\n\u{fffd}\n\u{fffd}z\u{e9}\n\u{fffd}\u{fffd}\u{fffd}\nend\u{fffd}";
    let lines: String = shown
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .map(|l| format!("[{l}] {}\n", l.chars().count()))
        .collect();
    let decls = "import Core.Input;\nimport Core.String;";
    prints_with(
        decls,
        "while (true) {\nif (var l = Input.readLine()) { Output.printLine(\"[{l}] {String.length(l)}\"); } else { break; }\n}",
        input,
        &lines,
    );
    prints_with(
        decls,
        "for (string l in Input.lines()) { Output.printLine(\"[{l}] {String.length(l)}\"); }",
        input,
        &lines,
    );
    prints_with(
        decls,
        "string s = Input.readAll();\nOutput.print(s);\nOutput.print(\"{String.length(s)}\");",
        input,
        &format!("{shown}{}", shown.chars().count()),
    );
    prints_with(
        "import Core.Input;\nimport Core.Bytes;",
        "Output.print(\"{Bytes.length(Input.readAllBytes())}\");",
        input,
        &input.len().to_string(),
    );
}

#[cfg(unix)]
#[test]
fn a_child_that_does_not_write_utf8_reads_as_the_replacement_character() {
    prints(
        "import Core.Process;\nimport Core.String;",
        "var r = Process.run(\"printf\", [\"a\\\\377\\\\342\\\\202b\"]);\n\
         Output.printLine(\"[{r.stdout}] {String.length(r.stdout)}\");",
        "[a\u{fffd}\u{fffd}b] 4\n",
    );
}

#[test]
fn a_response_line_that_can_shift_the_framing_faults_on_every_leg() {
    let decls = "import Core.Bytes;\nimport Core.Http.Response;\n\
        function wire(List<string> lines): string {\n\
        return Bytes.toString(new Response(200, b\"ok\", lines).serialize()) ?? \"\";\n}";
    prints(
        &format!("import Core.Http.Cookie;\n{decls}"),
        "Output.printLine(wire([\"X-A:b\", \"X-Content-Length: 1\", \"X-B: Transfer-Encoding: x\", \"Content-Length-X: \"]));\n\
         Response r = Response.text(200, \"ok\").withCookie(new Cookie(\"Content-Length\", \"v\"));\n\
         Output.printLine(Bytes.toString(r.serialize()) ?? \"\");",
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-A:b\r\nX-Content-Length: 1\r\nX-B: Transfer-Encoding: x\r\n\
         Content-Length-X: \r\n\r\nok\n\
         HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Type: text/plain\r\n\
         Set-Cookie: Content-Length=v; Path=/; Secure; HttpOnly; SameSite=Lax\r\n\r\nok\n",
    );
    let raw = [
        (
            " X-Folded: 1",
            "header ` X-Folded` starts with a space or a tab",
        ),
        ("\\tX: 1", "header `\tX` starts with a space or a tab"),
        ("no colon", "header line `no colon` has no `:`"),
        ("", "header line `` has no `:`"),
        (": v", "a header has an empty name"),
        (":", "a header has an empty name"),
        (
            "Content-Length: 99",
            "header `Content-Length` is written by the server",
        ),
        (
            "content-LENGTH : 99",
            "header `content-LENGTH ` is written by the server",
        ),
        (
            "Transfer-Encoding:chunked",
            "header `Transfer-Encoding` is written by the server",
        ),
    ];
    for (line, why) in raw {
        faults(
            decls,
            &format!("Output.printLine(\"a\");\nOutput.printLine(wire([\"X-A: b\", \"{line}\"]));"),
            "a\n",
            why,
        );
    }
    let built = "import Core.Http.Response;";
    faults(
        built,
        "Response r = Response.text(200, \"ok\").withHeader(\"Transfer-Encoding\", \"chunked\");\nOutput.printLine(\"{r.status}\");",
        "",
        "header `Transfer-Encoding` is written by the server",
    );
}

#[test]
fn a_cookie_field_that_can_add_an_attribute_faults_on_every_leg() {
    let decls = "import Core.Http.Cookie;";
    let value = "the value of cookie `sid` contains `;`, `,` or a blank";
    let path = "the path of cookie `sid` contains `;`, `,` or a blank";
    let name = "is empty or contains `=`, `;`, `,` or a blank";
    prints(
        &format!("{decls}\nimport Core.Http.HeaderSafety;"),
        "Output.printLine(new Cookie(\"a-b\", \"x=y%3B%20\u{e9}\", \"/a=b/\").render());\n\
         Output.printLine(new Cookie(\"e\", \"\", \"\").render());\n\
         Output.printLine(\"{HeaderSafety.isValidCookieValue(\"a;b\")} {HeaderSafety.isValidCookieName(\"a=b\")} {HeaderSafety.isValidCookieValue(\"a=b\")}\");",
        "a-b=x=y%3B%20\u{e9}; Path=/a=b/; Secure; HttpOnly; SameSite=Lax\n\
         e=; Path=; Secure; HttpOnly; SameSite=Lax\nfalse false true\n",
    );
    for bad in [";", ",", " ", "\\t", "\u{b}", "\u{c}"] {
        for (make, why) in [
            (format!("\"sid\", \"v{bad}w\""), value),
            (format!("\"sid\", \"v\", \"/{bad}\""), path),
            (format!("\"s{bad}\", \"v\""), name),
        ] {
            let body =
                format!("Output.printLine(\"a\");\nOutput.printLine(new Cookie({make}).render());");
            faults(decls, &body, "a\n", why);
        }
    }
    for (body, why) in [
        ("new Cookie(\"\", \"v\")", name),
        ("new Cookie(\"a=b\", \"v\")", name),
        ("new Cookie(\"sid\", \"v\").path(\"/;x\")", path),
        // `with` does not run the constructor.
        (
            "(new Cookie(\"sid\", \"v\") with { value = \"v; Domain=x\" })",
            value,
        ),
        (
            "(new Cookie(\"sid\", \"v\") with { cookiePath = \"/;x\" })",
            path,
        ),
        ("(new Cookie(\"sid\", \"v\") with { name = \"a=b\" })", name),
    ] {
        let body = format!("Output.printLine({body}.render());");
        faults(decls, &body, "", why);
    }
}

#[test]
fn a_uri_text_reads_back_as_the_same_uri_on_every_leg() {
    let decls = "import Core.UriModule.Uri;\nimport Core.UriModule.UriError;\n\
        function show(Uri u): string throws UriError {\n\
        Uri t = Uri.parse(u.toString())?;\nUri r = Uri.parse(u.toRawString())?;\n\
        return \"{u.toString()} {u.toRawString()} {t.host() ?? \"-\"} {r.host() ?? \"-\"} {t.scheme() ?? \"-\"} {u.equals(t)}\";\n}\n\
        function attempt(() -> Uri throws UriError make): string {\n\
        try { return show(make()); } catch (UriError e) { return e.message; }\n}";
    // PHP itself writes `/a/..//h/x` as `//h/x`, another host.
    let cases = [
        ("return Uri.parse(\"/a/..//h/x\")", "/.//h/x /a/..//h/x - - - true"),
        ("return Uri.parse(\"s:/a/..//h\")", "s:/.//h s:/a/..//h - - s true"),
        ("return Uri.parse(\"x/../a:b\")", "./a:b x/../a:b - - - true"),
        ("Uri b = Uri.parse(\"s:/a\")?;\nreturn b.withPath(\"//h\")", "s:/.//h s:/.//h - - s true"),
        ("Uri b = Uri.parse(\"s:/a/b\")?;\nreturn b.resolve(\"/..//h/x\")", "s:/.//h/x s:/.//h/x - - s true"),
        ("Uri b = Uri.parse(\"s://k//h\")?;\nreturn b.withHost(null)", "s:/.//h s:/.//h - - s true"),
        ("Uri b = Uri.parse(\"s:a:b\")?;\nreturn b.withScheme(null)", "./a:b ./a:b - - - true"),
        ("Uri b = Uri.parse(\"s:a\")?;\nreturn b.withPort(8)", "Cannot set a port without having a host"),
        ("Uri b = Uri.parse(\"s:a\")?;\nreturn b.withUserInfo(\"u\")", "Cannot set a userinfo without having a host"),
        ("Uri b = Uri.parse(\"//u@h\")?;\nreturn b.withHost(null)", "Cannot remove the host from a URI that has a userinfo"),
        ("return Uri.parse(\"//h:99999999999999999999/%zz\")", "The specified URI is malformed"),
        ("Uri b = Uri.parse(\"/a\")?;\nreturn b.resolve(\"//h:99999999999999999999\")", "The specified base URI must be absolute"),
        ("Uri b = Uri.parse(\"http://[::1]/\")?;\nreturn b.withPath(\"/a\")", "http://[0000:0000:0000:0000:0000:0000:0000:0001]/a http://[0000:0000:0000:0000:0000:0000:0000:0001]/a [0000:0000:0000:0000:0000:0000:0000:0001] [0000:0000:0000:0000:0000:0000:0000:0001] http true"),
    ];
    let body: String = cases
        .iter()
        .map(|(make, _)| {
            format!("Output.printLine(attempt(function(): Uri throws UriError {{ {make}?; }}));\n")
        })
        .collect();
    let want: String = cases.iter().map(|(_, w)| format!("{w}\n")).collect();
    prints(decls, &body, &want);
}
