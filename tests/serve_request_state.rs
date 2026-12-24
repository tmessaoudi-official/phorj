//! What one `phg serve` request leaves behind in the natives. A clock frozen by `Time.freeze` (a seed set
//! by `Random.seed`) was one
//! process-wide value, so one request froze it for every later request and for those running on the
//! other workers. A freeze (and a zone) made in a request lasts that request; one made in the web entry
//! is the start of every request of the worker, as its captured values are. A file lock a request kept
//! by `Runtime.exit` is released with it.
//!
//! serve has no PHP leg (`Http.serve` is transpile-refused): both factories must answer what the
//! program says.
use std::sync::Arc;
use std::time::Duration;

use phorj::serve::HandlerFactory;
use phorj::value::Value;

const HEAD: &str = "package Main;
import Core.Http;
import Core.Http.Request;
import Core.Http.Response;
import Core.Http.ServeConfig;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
";

const TIME: &str = "import Core.Time;
import Core.Time.Duration;
import Core.Time.Instant;
import Core.Time.Zone;
import Core.Time.ZoneError;
";

/// `/freeze` pins both, `/unfreeze` lets go, `/fault` pins and faults; every answer is
/// `<clock> <zone offset in seconds>`.
const ROUTES: &str = r#"
function pin(int ms, int hours): void {
  try { Time.freeze(ms); Zone.freezeSystem(Zone.fixed(Duration.hours(hours))); } catch (ZoneError e) { }
}
function read(): string {
  try {
    int ms = Instant.now().epochMilliseconds();
    string clock = if (ms > 1577836800000) { "real" } else { "{ms}" };
    return "{clock} {Zone.system().offsetAt(Instant.ofEpochSeconds(0)).toMilliseconds() / 1000}";
  } catch (ZoneError e) { return e.message; }
}
function route(Request req): string {
  if (req.path == "/freeze") { pin(1000, 1); }
  if (req.path == "/unfreeze") { Time.unfreeze(); Zone.unfreezeSystem(); }
  if (req.path == "/fault") { pin(1000, 1); List<int> xs = [1]; return "{xs[5]}"; }
  return read();
}
"#;

fn serve(body: &str) -> String {
    format!(
        "#[Entry(kind: EntryKind.Web)]\nfunction web(): void {{\n{body}\n  Http.serve(new ServeConfig(), \
         function(Request req): Response {{ return Response.text(200, route(req)); }});\n}}\n"
    )
}

fn factories(src: &str) -> [(&'static str, HandlerFactory); 2] {
    let prog = phorj::cli::parse_checked_program(src).expect("type-checks");
    let (vm_prog, reified) = phorj::cli::parse_checked_program_reified(src).expect("type-checks");
    [
        (
            "tree-walker",
            phorj::serve::web_interp_factory(Arc::new(prog))
                .map_err(|d| d.message)
                .expect("registers"),
        ),
        (
            "VM",
            phorj::serve::web_vm_factory(Arc::new(vm_prog), Arc::new(reified))
                .map_err(|d| d.message)
                .expect("registers"),
        ),
    ]
}

/// A body past the size that stays in memory; `/keep` is sent one.
const BIG: usize = 300_000;

/// The body one worker answers for each path in turn, `fault` for a request that faulted.
fn answers(factory: &HandlerFactory, paths: &[&str]) -> Vec<String> {
    let mut handler = factory();
    paths
        .iter()
        .map(|path| {
            let body = if *path == "/keep" { BIG } else { 0 };
            let mut raw =
                format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {body}\r\n\r\n")
                    .into_bytes();
            raw.resize(raw.len() + body, b'A');
            match handler(&raw) {
                Ok((Value::Bytes(b), _)) => String::from_utf8_lossy(&b)
                    .split("\r\n\r\n")
                    .nth(1)
                    .expect("a body")
                    .to_string(),
                Ok((other, _)) => panic!("the handler returned {}", other.type_name()),
                Err(_) => "fault".to_string(),
            }
        })
        .collect()
}

#[test]
fn a_freeze_made_by_a_request_ends_with_it() {
    // A freeze here pins `TZ`'s zone out of the answers.
    std::env::set_var("TZ", "UTC0");
    let src = format!("{HEAD}{TIME}{ROUTES}{}", serve(""));
    for (leg, factory) in factories(&src) {
        assert_eq!(
            answers(&factory, &["/", "/freeze", "/", "/fault", "/"]),
            ["real 0", "1000 3600", "real 0", "fault", "real 0"],
            "{leg}"
        );
    }
}

#[test]
fn a_freeze_made_by_the_web_entry_starts_every_request() {
    let src = format!("{HEAD}{TIME}{ROUTES}{}", serve("  pin(5000, 2);"));
    for (leg, factory) in factories(&src) {
        for worker in 1..=2 {
            assert_eq!(
                answers(
                    &factory,
                    &["/", "/freeze", "/", "/unfreeze", "/", "/fault", "/"]
                )
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != 3)
                .map(|(_, a)| a.as_str())
                .collect::<Vec<_>>(),
                [
                    "5000 7200",
                    "1000 3600",
                    "5000 7200",
                    "5000 7200",
                    "fault",
                    "5000 7200"
                ],
                "{leg}, worker {worker}"
            );
        }
    }
}

/// DEC-865: `/seed` seeds and draws, `/` draws. A seed ends with its request; one the web entry set starts
/// every request.
#[test]
fn a_seed_set_by_a_request_ends_with_it() {
    let routes = r#"import Core.Random;
function route(Request req): string {
  if (req.path == "/seed") { Random.seed(7); }
  if (req.path == "/fault") { Random.seed(7); List<int> xs = [1]; return "{xs[5]}"; }
  return "{Random.nextInt()} {Random.nextInt()}";
}
"#;
    let paths = ["/seed", "/", "/fault", "/", "/seed"];
    let src = format!("{HEAD}{routes}{}", serve(""));
    for (leg, factory) in factories(&src) {
        let got = answers(&factory, &paths);
        let seeded = &got[0];
        assert_eq!(&got[4], seeded, "{leg}");
        assert!(got[1] != *seeded && got[3] != *seeded, "{leg}: {got:?}");
        assert_ne!(got[1], got[3], "{leg}: unseeded requests share one stream");
    }
    let src = format!("{HEAD}{routes}{}", serve("  Random.seed(7);"));
    for (leg, factory) in factories(&src) {
        let got = answers(&factory, &paths);
        let same = [0, 1, 3, 4].iter().all(|&i| got[i] == got[0]);
        assert!(same, "{leg}: {got:?}");
    }
}

/// `Runtime.exit` ends the request, not the server: the lock it was inside is free for the next one,
/// which used to wait for ever.
#[test]
fn a_request_that_exits_inside_a_lock_releases_it() {
    let lock = std::env::temp_dir().join(format!("phorj-serve-exit-lock-{}", std::process::id()));
    let src = format!(
        "{HEAD}import Core.Runtime;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
function route(Request req): string {{
  try {{
    return FileSystem.withLock(\"{}\", function(): string throws FileSystemError {{
      if (req.path == \"/exit\") {{ Runtime.exit(4); }}
      return \"held\";
    }});
  }} catch (FileSystemError e) {{ return e.message; }}
}}
{}",
        lock.display(),
        serve("")
    );
    for (leg, factory) in factories(&src) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(answers(&factory, &["/", "/exit", "/"]));
        });
        let got = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| panic!("{leg}: the second request waits for ever"));
        assert_eq!(got, ["held", "fault", "held"], "{leg}");
    }
    let _ = std::fs::remove_file(&lock);
}

/// A large body lives in a temporary file while its request is served, then its space is freed. Kept in
/// captured state it used to stay for the life of the server, one file per upload. Read later it is a
/// fault, never another request's body; one the web entry made stays for every request.
#[test]
fn a_large_body_ends_with_its_request() {
    let src = format!(
        "{HEAD}import Core.Bytes;
import Core.String;
class Box {{ constructor(public mutable Request? r) {{}} }}
#[Entry(kind: EntryKind.Web)]
function web(): void {{
  Request own = Request.fake(\"POST\", \"/\").withBody(Bytes.fromString(String.repeat(\"ab\", {BIG})));
  Box box = new Box(null);
  Http.serve(new ServeConfig(), function(Request req): Response {{
    if (req.path == \"/keep\") {{ box.r = req; return Response.text(200, \"{{Bytes.length(req.body.bytes())}}\"); }}
    if (req.path == \"/read\") {{
      if (var r = box.r) {{ return Response.text(200, \"{{Bytes.length(r.body.bytes())}}\"); }}
      return Response.text(200, \"none\");
    }}
    return Response.text(200, \"{{Bytes.length(own.body.bytes())}}\");
  }});
}}
"
    );
    let (big, own) = (BIG.to_string(), (2 * BIG).to_string());
    for (leg, factory) in factories(&src) {
        for worker in 1..=2 {
            assert_eq!(
                answers(
                    &factory,
                    &["/", "/read", "/keep", "/", "/read", "/keep", "/"]
                ),
                [&own, "none", &big, &own, "fault", &big, &own],
                "{leg}, worker {worker}"
            );
        }
    }
}
