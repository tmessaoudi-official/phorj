//! What someone else's text may cost: the pairs of a request and the price of a password hash are bounded,
//! at the same number on every leg.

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

/// What `body` prints on the three legs, which must be the same; `Err` holds the fault they share.
fn agree(imports: &str, body: &str) -> Result<String, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let src = format!(
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;
{imports}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
{body}
}}
"
    );
    let text = cmd_transpile(&src).expect("program transpiles");
    let vm = cmd_run(&src);
    assert_eq!(cmd_treewalk(&src), vm, "tree-walker, vm");
    let Some(php) = php_bin() else { return vm };
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-bounds-{}-{n}.php", std::process::id()));
    std::fs::write(&file, &text).unwrap();
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_file(&file);
    let shown = String::from_utf8_lossy(&out.stdout);
    match &vm {
        Ok(want) => assert_eq!(&shown, want, "php"),
        Err(_) => assert!(!out.status.success(), "php does not fault: {shown}"),
    }
    vm
}

#[test]
fn a_request_brings_ten_thousand_pairs_and_no_more() {
    let imports = "import Core.Bytes;\nimport Core.Http.Request;\nimport Core.List;\nimport Core.Map;\nimport Core.String;";
    let form = "content-type: application/x-www-form-urlencoded";
    for (what, head, unit, after, tail) in [
        (
            "query",
            "GET /?a".to_string(),
            "&b=1",
            " HTTP/1.1{nl}{nl}",
            "",
        ),
        (
            "cookies",
            "GET / HTTP/1.1{nl}Cookie: a".to_string(),
            ";b=1",
            "{nl}{nl}",
            "",
        ),
        (
            "form",
            format!("POST / HTTP/1.1{{nl}}{form}{{nl}}{{nl}}a"),
            "&b=1",
            "",
            "",
        ),
        (
            "headers",
            "GET / HTTP/1.1".to_string(),
            "{nl}b: 1",
            "{nl}{nl}",
            "",
        ),
    ] {
        let line = |n: usize| {
            format!(
                "    if (var r = Request.parse(Bytes.fromString(\"{head}\" + String.repeat(\"{unit}\", {n}) + \"{after}{tail}\"))) {{
        Output.printLine(\"{{List.length(r.query.getAll(\"b\"))}} {{List.length(r.cookies.getAll(\"b\"))}} {{List.length(r.form.getAll(\"b\"))}} {{List.length(r.headers.getAll(\"b\"))}}\");
    }} else {{ Output.printLine(\"malformed\"); }}\n"
            )
        };
        let body = format!(
            "    string nl = Bytes.toString(b\"\\x0d\\x0a\") ?? \"\";\n{}{}",
            line(10_000),
            line(10_001)
        );
        let printed = agree(imports, &body).expect(what);
        let counts = match what {
            "query" => "10000 0 0 0",
            "cookies" => "0 10000 0 0",
            "form" => "0 0 10000 0",
            _ => "0 0 0 10000",
        };
        assert_eq!(printed, format!("{counts}\nmalformed\n"), "{what}");
    }
}

/// A request built from another one keeps its body, also one that went to a file.
#[test]
fn a_rebuilt_request_keeps_its_body() {
    let imports =
        "import Core.Bytes;\nimport Core.Http.Request;\nimport Core.List;\nimport Core.String;";
    let body = r#"    for (int n in [3, 400000]) {
        Request r = Request.fake("POST", "/u").withBody(Bytes.fromString(String.repeat("x", n)));
        Request more = r.withHeader("a", "b").withCookie("c", "d").withLocalPort(7);
        Output.printLine("{String.length(more.body.text())} {more.headers.get("a") ?? "-"} {more.cookies.get("c") ?? "-"}");
    }"#;
    assert_eq!(agree(imports, body), Ok("3 b d\n400000 b d\n".into()));
}

#[test]
fn a_password_hash_states_a_price_within_reason() {
    let ask = |hash: &str| {
        let body = format!(
            "    Output.printLine(\"{{Cryptography.verifyPassword(\"password\", \"{hash}\")}}\");"
        );
        agree("import Core.Cryptography;", &body)
    };
    let hash = |m: u64, t: u64| {
        format!("$argon2id$v=19$m={m},t={t},p=1$c29tZXNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
    };
    for (m, t) in [
        (2_097_153, 1),
        (2_097_152, 3),
        (4_294_967_295, 1),
        (8, 524_289),
        (65_536, 4_294_967_295),
    ] {
        let fault = ask(&hash(m, t)).expect_err("a fault");
        assert!(
            fault.contains("the hash asks for too much memory or too many passes"),
            "{fault}"
        );
    }
    for hash in [hash(1024, 2), hash(4_294_967_296, 1), "x".into()] {
        assert_eq!(ask(&hash), Ok("false\n".into()), "{hash}");
    }
}

/// What is a hash of "password" to one leg is one to all: the shapes PHP reads, and not `crypt()`'s.
#[test]
fn the_same_texts_are_password_hashes_on_every_leg() {
    let id = "$argon2id$v=19$m=64,t=2,p=1$QjlDbWtjZC5nTWt5N2RVVA$O8rVo/Lvdti8vdCRAzAjKBS+Af2b2yY6/+v+P4385cg";
    let first =
        "$argon2id$m=64,t=1,p=1$oadSbDXd33TxU4853A53vA$8mMzCrZcEPxNZH9deJhw7ROw5ZaiK40AQ/5+awJLuvE";
    let salt = "$argon2id$v=19$m=64,t=1,p=1$AQIDBAUGBwgJCgsMDQ4PEA$";
    // A salt of 8, 49 and 100 bytes; a digest of 4, 9, 65 and 128.
    let sizes = [
        "$argon2id$v=19$m=64,t=1,p=1$AQIDBAUGBwg$8eu2MQ".to_string(),
        "$argon2id$v=19$m=64,t=1,p=1$AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyAhIiMkJSYnKCkqKywtLi8wMQ$\
         qKmQRcSdFt92GN/Cl/GDVg0G/JnqsgEPsyNF6G9ZY/M"
            .to_string(),
        "$argon2id$v=19$m=64,t=1,p=2$AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyAhIiMkJSYnKCkqKywtLi8wMTIzNDU2\
         Nzg5Ojs8PT4/QEFCQ0RFRkdISUpLTE1OT1BRUlNUVVZXWFlaW1xdXl9gYWJjZA$r6lrPx5MQBqR"
            .to_string(),
        format!(
            "{salt}P9G38zXUAPIG9gjqNsroRTYx0uxpp4xxqeNKAY7c+r/BnUtgOCYMV7aXyGQ+X6CC6esPIqoZeHKmEMNe+p9x34M"
        ),
        format!(
            "{salt}5rlzMFTY89VmCtwqcO12M2cLEtxrVbZXhvN5sFiV+DnHA8XYbQIh+9U/il1yqmMA3Q2UxGxztZu0G1Vzx8ntOQ1Oci1Sc\
             OXL0NjFGPvlmm2p1vjaxVt/ZEyyebbqLO++0UCnpRVarKyyIRnGWMxNjYI4+SbmDxuip6oVEgN/kIs"
        ),
    ];
    let mut hashes: Vec<(String, bool)> = sizes.map(|h| (h, true)).into();
    // Bits left over at the end of a salt, and a digest of 3 bytes.
    let salt_bits = "$argon2id$v=19$m=64,t=1,p=1$AQIDBAUGBwh$8eu2MQ";
    hashes.extend([
        (salt_bits.to_string(), false),
        (format!("{salt}5rlz"), false),
    ]);
    hashes.extend([
        (id.to_string(), true),
        (first.to_string(), true),
        (first.replace("$m", "$v=16$m"), true),
        (first.replace("$m", "$v=19$m"), false),
        ("abJnggxhB/yWI".to_string(), false), // `crypt("password", "ab")`
    ]);
    for (from, to) in [
        ("$v=19", ""),
        ("m=64,t=2", "t=2,m=64"),
        (",p=1", ""),
        (",p=1", ",p=1,keyid=YQ"),
        ("argon2id", "argon2d"),
        ("argon2id", "argon2"),
        ("m=64", "m=064"),
        ("t=2", "t=0"),
        ("p=1", "p=0"),
        ("p=1", "p=9"),
        ("v=19", "v=17"),
        ("385cg", "385cg=="),
        ("385cg", "385cg "),
        ("385cg", "385cg\\n"),
        ("385cg", "385cg\\u{0}"),
        ("385cg", "385cg\\u{0}x"),
        // No hash, so what it would cost does not matter.
        ("m=64,t=2,p=1", "m=4000000,t=2,x"),
        ("m=64,t=2,p=1", "m=4000000,t=0,p=1"),
        ("m=64,t=2,p=1", "m=4000000,t=2,p=0"),
        ("m=64,t=2,p=1", "m=4000000,t=2,p=z"),
        ("m=64,t=2,p=1", "m=04000000,t=2,p=1"),
        ("m=64,t=2,p=1", "m=4000000,t=2,p=99999999"),
        ("64,t=2,p=1$QjlDbWtjZC5nTWt5N2RVVA", "4000000,t=2,p=1"),
        ("64,t=2,p=1$QjlDbWtjZC5nTWt5N2RVVA", "4000000,t=2,p=1$QjlD"),
        ("64,t=2,p=1$QjlDbWtjZC5nTWt5N2RVVA", "4000000,t=2,p=1$!!!!"),
        (
            "64,t=2,p=1$QjlDbWtjZC5nTWt5N2RVVA",
            "4000000,t=2,p=1$QjlDbWtjZC5nTWt5N2RVV",
        ),
    ] {
        let not = id.replace(from, to);
        assert_ne!(not, id, "{from}");
        hashes.push((not, false));
    }
    let empty = id.replace("m=64", "m=4000000");
    let (no_digest, _) = empty.rsplit_once('$').unwrap();
    hashes.push((format!("{no_digest}$"), false));
    hashes.push((format!("{empty}\\n"), false));
    // A salt of 7 bytes.
    let short = "64,t=2,p=1$AQIDBAUGBw";
    hashes.push((
        id.replace("64,t=2,p=1$QjlDbWtjZC5nTWt5N2RVVA", short),
        false,
    ));
    let asks: String = hashes
        .iter()
        .map(|(h, _)| {
            format!("    Output.printLine(\"{{Cryptography.verifyPassword(\"password\", \"{h}\")}}\");\n")
        })
        .collect();
    let printed = agree("import Core.Cryptography;", &asks).expect("no fault");
    for ((hash, want), got) in hashes.iter().zip(printed.lines()) {
        assert_eq!(got, want.to_string(), "{hash}");
    }
}
