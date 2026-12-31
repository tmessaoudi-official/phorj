//! DEC-761 — `#[Entry(kind: EntryKind.WebStart)]`: the function `phg serve` runs ONCE, its value given to
//! the web entry on every worker. The served tests drive the shipped binary over real sockets, on both
//! engines.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = r#"package Main;
import Core.Http;
import Core.Http.Request;
import Core.Http.Response;
import Core.Http.ServeConfig;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
"#;

/// Serve `src` (`DIR` = a private folder) with two workers, send `requests` requests, and return the
/// distinct answers, what the server printed, and the folder's `log` file.
fn served(tag: &str, engine: &[&str], src: &str, requests: usize) -> (Vec<String>, String, String) {
    let dir = std::env::temp_dir().join(format!("phorj-web-start-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("serve.phg");
    let path = dir.to_str().unwrap().replace('\\', "/");
    std::fs::write(&file, src.replace("DIR", &path)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("serve")
        .arg(&file)
        .args(["--workers", "2"])
        .args(engine)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let mut seen = Vec::new();
    let port: u16 = loop {
        let Some(Ok(line)) = lines.next() else {
            let _ = child.kill();
            panic!("phg serve exited before listening:\n{}", seen.join("\n"));
        };
        if let Some(rest) = line.strip_prefix("phg serve: listening on http://127.0.0.1:") {
            break rest.trim().parse().unwrap();
        }
        seen.push(line);
    };
    std::thread::spawn(move || for _ in lines {});
    // Connections held open together: a worker owns its connection, so both workers must answer.
    let mut open: Vec<TcpStream> = (0..requests)
        .map(|_| {
            let c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            c
        })
        .collect();
    let mut bodies: Vec<String> = open
        .iter_mut()
        .map(|c| {
            c.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
                .unwrap();
            let mut text = String::new();
            c.read_to_string(&mut text).unwrap();
            text.split_once("\r\n\r\n").unwrap().1.to_string()
        })
        .collect();
    bodies.sort();
    bodies.dedup();
    let _ = child.kill();
    let mut printed = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut printed)
        .unwrap();
    let _ = child.wait();
    let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    (bodies, printed, log)
}

const TOKEN: &str = r#"import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.Random;
#[Entry(kind: EntryKind.WebStart)]
function start(): string {
    try { FileSystem.appendText("DIR/log", "started\n"); } catch (FileSystemError e) { return e.message; }
    Output.printLine("ready");
    return "{Random.secureInt(1, 1000000000)}";
}
#[Entry(kind: EntryKind.Web)]
function web(string token): void {
    Http.serve(new ServeConfig(port: 0), function(Request req): Response { return Response.text(200, token); });
}
"#;

fn one_token(tag: &str, engine: &[&str]) {
    let (answers, printed, log) = served(tag, engine, &format!("{HEAD}{TOKEN}"), 12);
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers[0].parse::<u64>().is_ok(), "{answers:?}");
    assert_eq!(log, "started\n", "the start function runs once");
    assert_eq!(printed, "ready\n", "its banner is printed once");
}

#[test]
fn twelve_requests_to_two_workers_see_one_token_on_the_vm() {
    one_token("vm", &[]);
}

#[test]
fn twelve_requests_to_two_workers_see_one_token_on_the_tree_walker() {
    one_token("tw", &["--tree-walker"]);
}

/// Lists, maps, bytes, an alias, and a `#[Config]` parameter beside the value.
#[test]
fn every_plain_shape_reaches_the_workers() {
    let src = format!(
        "{HEAD}import Core.Map;\nimport Core.Runtime.Config;\n{}",
        r#"
type Setup = Map<string, List<int>>;
class App { constructor(public string name) {} }
#[Config]
function app(): App { return new App("app"); }
#[Entry(kind: EntryKind.WebStart)]
function start(App a): Setup { return ["ports" => [80, 443], a.name => [1]]; }
#[Entry(kind: EntryKind.Web)]
function web(App a, Map<string, List<int>> setup): void {
    string text = "{setup["ports"][1] + 1} {setup[a.name][0]} {Map.size(setup)}";
    Http.serve(new ServeConfig(port: 0), function(Request req): Response { return Response.text(200, text); });
}
"#
    );
    for (tag, engine) in [("shape-vm", &[][..]), ("shape-tw", &["--tree-walker"][..])] {
        let (answers, _, _) = served(tag, engine, &src, 4);
        assert_eq!(answers, ["444 1 2"], "{tag}");
    }
}

/// A start function that faults stops the server before it listens, on both engines.
#[test]
fn a_fault_in_the_start_function_stops_the_server() {
    let src = format!(
        "{HEAD}{}",
        r#"
#[Entry(kind: EntryKind.WebStart)]
function start(): int { List<int> none = new List<int>(); return none[3]; }
#[Entry(kind: EntryKind.Web)]
function web(int n): void {
    Http.serve(new ServeConfig(port: 0), function(Request req): Response { return Response.text(200, "{n}"); });
}
"#
    );
    let file =
        std::env::temp_dir().join(format!("phorj-web-start-fault-{}.phg", std::process::id()));
    std::fs::write(&file, src).unwrap();
    for engine in [&[][..], &["--tree-walker"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg("serve")
            .arg(&file)
            .args(engine)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{err}");
        assert!(
            err.contains("index out of range") && !err.contains("listening"),
            "{err}"
        );
    }
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_shapes_a_start_function_may_not_have() {
    let refused = |start: &str, web: &str, why: &str| {
        let src = format!("{HEAD}import Core.Output;\n{start}\n{web}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"x\"); }}\n");
        let err = cmd_check(&src).expect_err(why);
        assert!(
            err.contains("[E-ENTRY-SIG]") && err.contains(why),
            "{why}: {err}"
        );
    };
    let s = "#[Entry(kind: EntryKind.WebStart)] function start";
    let w = "#[Entry(kind: EntryKind.Web)] function web";
    let web = format!("{w}(string t): void {{}}");
    refused(
        &format!("{s}(): float {{ return 1.5; }}"),
        &web,
        "returns `float`, which is not plain data",
    );
    refused(
        &format!("{s}(): string? {{ return null; }}"),
        &web,
        "not plain data",
    );
    refused(&format!("{s}(): void {{}}"), &web, "not plain data");
    refused(
        &format!("{s}(): List<Request> {{ return new List<Request>(); }}"),
        &web,
        "not plain data",
    );
    refused(
        &format!("{s}(int n): string {{ return \"\"; }}"),
        &web,
        "takes a parameter",
    );
    refused(
        &format!("{s}(): string {{ return \"\"; }}"),
        "",
        "has no `Web` entry",
    );
    let start = format!("{s}(): string {{ return \"\"; }}");
    for web in [
        "(): void {}",
        "(int t): void {}",
        "(string t, string u): void {}",
    ] {
        refused(&start, &format!("{w}{web}"), "does not take the value");
    }
    refused(
        "class A { #[Entry(kind: EntryKind.WebStart)] static function start(): string { return \"\"; } }",
        &web,
        "is a class method",
    );
}

#[test]
fn one_start_function_per_program() {
    let src = format!(
        "{HEAD}#[Entry(kind: EntryKind.WebStart)] function a(): string {{ return \"\"; }}\n\
         #[Entry(kind: EntryKind.WebStart)] function b(): string {{ return \"\"; }}\n\
         #[Entry(kind: EntryKind.Web)] function web(string t): void {{}}\n"
    );
    let err = cmd_check(&src).expect_err("two start functions");
    assert!(err.contains("[E-DUPLICATE-ENTRY-KIND]"), "{err}");
}

/// `phg run` runs the `Cli` entry and never the start function; the PHP leg has no server, and refuses
/// the program as it does every `Http.serve` one.
#[test]
fn only_serve_runs_it() {
    let src = format!(
        "{HEAD}{}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"cli\"); }}\n",
        TOKEN.replace("DIR", "/nowhere")
    );
    assert_eq!(cmd_run(&src).unwrap(), "cli\n");
    assert_eq!(cmd_treewalk(&src).unwrap(), "cli\n");
    let err = cmd_transpile(&src).expect_err("a served program does not transpile");
    assert!(err.contains("E-TRANSPILE"), "{err}");
}

/// The web entry and the start function are the ones declared so, wherever others of the same name stand.
#[test]
fn an_entry_that_shares_its_name() {
    let web = |params: &str, says: &str| {
        format!(
            "#[Entry(kind: EntryKind.Web)]\nfunction web({params}): void {{\nHttp.serve(new ServeConfig(port: 0), \
             function(Request req): Response {{ return Response.text(200, {says}); }});\n}}\n"
        )
    };
    let start =
        "#[Entry(kind: EntryKind.WebStart)]\nfunction start(): string { return \"right\"; }\n";
    let other_webs = "function web(int n): void { panic(\"int\"); }\n\
                      function web(bool b): void { panic(\"bool\"); }\n";
    let other_starts = "function start(int n): string { return \"wrong\"; }\n";
    let given = (
        format!("{start}{}", web("string token", "token")),
        format!("{other_starts}{other_webs}"),
    );
    let alone = (web("", "\"right\""), other_webs.to_string());
    for engine in [&[][..], &["--tree-walker"]] {
        for (k, (own, others)) in [&given, &alone].into_iter().enumerate() {
            for (j, src) in [format!("{own}{others}"), format!("{others}{own}")]
                .iter()
                .enumerate()
            {
                let tag = format!("shared-{k}-{j}-{}", engine.len());
                let src = format!("{HEAD}import Core.Abort.panic;\n{src}");
                let (answers, ..) = served(&tag, engine, &src, 3);
                assert_eq!(answers, ["right"], "{engine:?}\n{src}");
            }
        }
    }
}

/// A served program without a `Cli` entry may have a function named `main`, and call it.
#[test]
fn a_helper_named_main_is_called() {
    let src = r#"function main(): int { return 7; }
#[Entry(kind: EntryKind.Web)]
function web(): void {
    int early = main();
    Http.serve(new ServeConfig(port: 0), function(Request req): Response { return Response.text(200, "{early} {main()}"); });
}
"#;
    for engine in [&[][..], &["--tree-walker"]] {
        let tag = format!("helper-main-{}", engine.len());
        let (answers, ..) = served(&tag, engine, &format!("{HEAD}{src}"), 3);
        assert_eq!(answers, ["7 7"], "{engine:?}");
    }
}
