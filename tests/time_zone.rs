//! R2a (DEC-708, ruled by DEC-721..726) — the machine's zone and the offset date-time.
//!
//! `Zone.system()` reads the zone the way glibc does (`TZ`, else `/etc/localtime`; a `TZ` naming no
//! file is a POSIX rule), parses the zone file in pure Phorj, and throws `ZoneError` when it cannot
//! name a zone (DEC-723). The expected offsets were read from the same bytes by Python's `zoneinfo`
//! (`tests/fixtures/tz/make_fixtures.py`), an independent reader, never by this one.
//!
//! The system cases run the `phg` binary and `php` as child processes, so each gets its own `TZ`;
//! the rest run in process on the three legs.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Time;
"#;

/// The `Core.Time` types a program may name; each is imported only when the body uses it, since the
/// CLI refuses an unused import (`E-UNUSED-IMPORT`).
const TYPES: &[&str] = &["Instant", "Duration", "Zone", "ZoneError", "OffsetDateTime"];

/// Every instant the zone cases print (epoch seconds): before the first transition, each side of
/// every transition, the footer's winter and summer, both 2026 Paris changes to the second, 2100.
const INSTANTS: &str = "[-2000000000, -1000000001, -1000000000, 0, 999999999, 1000000000, \
    1100000000, 1200000000, 1215000000, 1774745999, 1774746000, 1792889999, 1792890000, 4102444800]";

fn program(body: &str) -> String {
    let imports: String = TYPES
        .iter()
        .filter(|t| body.contains(*t))
        .map(|t| format!("import Core.Time.{t};\n"))
        .collect();
    format!("{HEAD}{imports}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n")
}

/// Prints every instant of [`INSTANTS`] at `zone` (a Phorj expression of type `Zone` that may throw).
fn print_zone(zone: &str) -> String {
    program(&format!(
        "try {{\n  Zone z = {zone};\n  for (int t in {INSTANTS}) {{ Output.printLine(Instant.ofEpochSeconds(t).at(z).toIso()); }}\n}} catch (ZoneError e) {{ Output.printLine(\"ZoneError: {{e.message}}\"); }}"
    ))
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tz")
}

/// A fresh directory per call: `cargo test` runs these tests as threads of one process, so a name
/// built from the pid alone was shared, and one test removed it while another ran PHP in it.
fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("phorj-tz-{tag}-{}-{n}", std::process::id()));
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

/// The in-process legs: tree-walker, VM, and the transpiled PHP. Env-independent programs only.
fn agree(src: &str, expected: &str) {
    assert_eq!(
        cmd_treewalk(src).expect("tree-walker runs"),
        expected,
        "tree-walker"
    );
    assert_eq!(cmd_run(src).expect("vm runs"), expected, "vm");
    if let Some(php) = php_bin() {
        assert_eq!(
            php_out(&php, src, "agree", &[], Path::new(".")),
            expected,
            "php"
        );
    }
}

fn php_out(php: &str, src: &str, tag: &str, env: &[(&str, &str)], cwd: &Path) -> String {
    let dir = scratch(&format!("{tag}-php"));
    let file = dir.join("prog.php");
    std::fs::write(&file, cmd_transpile(src).expect("program transpiles")).unwrap();
    let mut cmd = Command::new(php);
    cmd.arg(&file).current_dir(cwd);
    cmd.env_remove("TZ").env_remove("TZDIR");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("php runs");
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The child-process legs: `phg run`, `phg run --tree-walker`, and the transpiled PHP, each with
/// `env` (and no inherited `TZ`/`TZDIR`).
fn agree_with_env(tag: &str, src: &str, env: &[(&str, &str)], expected: &str) {
    agree_in(Path::new("."), tag, src, env, expected);
}

/// The same, run in the folder `cwd`.
fn agree_in(cwd: &Path, tag: &str, src: &str, env: &[(&str, &str)], expected: &str) {
    let dir = scratch(tag);
    let file = dir.join("prog.phg");
    std::fs::write(&file, src).unwrap();
    for walker in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_phg"));
        cmd.arg("run");
        if walker {
            cmd.arg("--tree-walker");
        }
        cmd.arg(&file).current_dir(cwd);
        cmd.env_remove("TZ").env_remove("TZDIR");
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("phg runs");
        assert!(
            out.status.success(),
            "{tag} (tree-walker: {walker}) failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            expected,
            "{tag} (tree-walker: {walker})"
        );
    }
    if let Some(php) = php_bin() {
        assert_eq!(php_out(&php, src, tag, env, cwd), expected, "{tag} (php)");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn lines(xs: &[&str]) -> String {
    xs.iter().map(|l| format!("{l}\n")).collect()
}

// Read from `fat.tzif` by zoneinfo (make_fixtures.py): the transitions, then the Paris footer.
const FAT: &[&str] = &[
    "1906-08-16T20:36:01+00:09:21",
    "1938-04-24T22:22:40+00:09:21",
    "1938-04-24T23:13:20+01:00",
    "1970-01-01T01:00:00+01:00",
    "2001-09-09T02:46:39+01:00",
    "2001-09-09T03:46:40+02:00",
    "2004-11-09T12:33:20+01:00",
    "2008-01-10T22:20:00+01:00",
    "2008-07-02T14:00:00+02:00",
    "2026-03-29T01:59:59+01:00",
    "2026-03-29T03:00:00+02:00",
    "2026-10-25T02:59:59+02:00",
    "2026-10-25T02:00:00+01:00",
    "2100-01-01T01:00:00+01:00",
];

// `slim.tzif`: one transition, then the footer for everything after it.
const SLIM: &[&str] = &[
    "1906-08-16T20:36:01+00:09:21",
    "1938-04-24T22:22:40+00:09:21",
    "1938-04-24T23:13:20+01:00",
    "1970-01-01T01:00:00+01:00",
    "2001-09-09T03:46:39+02:00",
    "2001-09-09T03:46:40+02:00",
    "2004-11-09T12:33:20+01:00",
    "2008-01-10T22:20:00+01:00",
    "2008-07-02T14:00:00+02:00",
    "2026-03-29T01:59:59+01:00",
    "2026-03-29T03:00:00+02:00",
    "2026-10-25T02:59:59+02:00",
    "2026-10-25T02:00:00+01:00",
    "2100-01-01T01:00:00+01:00",
];

// `v1.tzif` and `nofooter.tzif`: no rule, so the last transition's offset holds for ever.
const NO_RULE: &[&str] = &[
    "1906-08-16T20:36:01+00:09:21",
    "1938-04-24T22:22:40+00:09:21",
    "1938-04-24T23:13:20+01:00",
    "1970-01-01T01:00:00+01:00",
    "2001-09-09T02:46:39+01:00",
    "2001-09-09T03:46:40+02:00",
    "2004-11-09T12:33:20+01:00",
    "2008-01-10T22:20:00+01:00",
    "2008-07-02T13:00:00+01:00",
    "2026-03-29T01:59:59+01:00",
    "2026-03-29T02:00:00+01:00",
    "2026-10-25T01:59:59+01:00",
    "2026-10-25T02:00:00+01:00",
    "2100-01-01T01:00:00+01:00",
];

// The Paris rule alone, read proleptically (zoneinfo on a footer-only file). Not glibc: glibc reads
// every year before 1970 with 1970's dates.
const PARIS_RULE: &[&str] = &[
    "1906-08-16T22:26:40+02:00",
    "1938-04-25T00:13:19+02:00",
    "1938-04-25T00:13:20+02:00",
    "1970-01-01T01:00:00+01:00",
    "2001-09-09T03:46:39+02:00",
    "2001-09-09T03:46:40+02:00",
    "2004-11-09T12:33:20+01:00",
    "2008-01-10T22:20:00+01:00",
    "2008-07-02T14:00:00+02:00",
    "2026-03-29T01:59:59+01:00",
    "2026-03-29T03:00:00+02:00",
    "2026-10-25T02:59:59+02:00",
    "2026-10-25T02:00:00+01:00",
    "2100-01-01T01:00:00+01:00",
];

const UTC: &[&str] = &[
    "1906-08-16T20:26:40+00:00",
    "1938-04-24T22:13:19+00:00",
    "1938-04-24T22:13:20+00:00",
    "1970-01-01T00:00:00+00:00",
    "2001-09-09T01:46:39+00:00",
    "2001-09-09T01:46:40+00:00",
    "2004-11-09T11:33:20+00:00",
    "2008-01-10T21:20:00+00:00",
    "2008-07-02T12:00:00+00:00",
    "2026-03-29T00:59:59+00:00",
    "2026-03-29T01:00:00+00:00",
    "2026-10-25T00:59:59+00:00",
    "2026-10-25T01:00:00+00:00",
    "2100-01-01T00:00:00+00:00",
];

#[test]
fn the_system_zone_reads_the_zone_file_tz_names_on_every_leg() {
    let src = print_zone("Zone.system()");
    let dir = fixtures();
    let fat = dir.join("fat.tzif");
    let slim = dir.join("slim.tzif");
    let (fat, slim, dir) = (
        fat.to_str().unwrap(),
        slim.to_str().unwrap(),
        dir.to_str().unwrap(),
    );
    agree_with_env("fat", &src, &[("TZ", fat)], &lines(FAT));
    agree_with_env("colon", &src, &[("TZ", &format!(":{slim}"))], &lines(SLIM));
    agree_with_env(
        "tzdir",
        &src,
        &[("TZDIR", dir), ("TZ", "v1.tzif")],
        &lines(NO_RULE),
    );
    agree_with_env(
        "nofooter",
        &src,
        &[("TZDIR", dir), ("TZ", ":nofooter.tzif")],
        &lines(NO_RULE),
    );
    // A folder whose name reads as a PHP stream.
    let cwd = scratch("stream");
    std::fs::create_dir(cwd.join("php:")).unwrap();
    std::fs::copy(fixtures().join("v1.tzif"), cwd.join("php:/v1.tzif")).unwrap();
    agree_in(
        &cwd,
        "stream",
        &src,
        &[("TZDIR", "php:/"), ("TZ", "v1.tzif")],
        &lines(NO_RULE),
    );
    std::fs::remove_dir_all(&cwd).unwrap();
}

#[test]
fn a_tz_naming_no_file_is_a_rule_and_an_empty_tz_is_utc() {
    let src = print_zone("Zone.system()");
    let empty = scratch("empty-tzdir");
    let empty = empty.to_str().unwrap();
    agree_with_env(
        "rule",
        &src,
        &[("TZDIR", empty), ("TZ", "CET-1CEST,M3.5.0,M10.5.0/3")],
        &lines(PARIS_RULE),
    );
    agree_with_env("empty", &src, &[("TZ", "")], &lines(UTC));
    // DEC-727: a bare `UTC`, `GMT` or `UCT`, or its `Etc/` name (DEC-732), naming no zone file (a slim
    // image with no tzdata) is UTC, as glibc and Python read it.
    for name in ["UTC", "GMT", "UCT", ":UTC", "Etc/UTC", "Etc/GMT", "Etc/UCT"] {
        agree_with_env(
            "bare-utc",
            &src,
            &[("TZDIR", empty), ("TZ", name)],
            &lines(UTC),
        );
    }
}

/// `TZ` unset and `TZ=:` read `/etc/localtime` (UTC when it is absent). Its zone differs per machine,
/// so the legs are held to each other, with the VM's output as the expectation.
#[test]
fn an_unset_or_bare_colon_tz_reads_etc_localtime_alike_on_every_leg() {
    let src = print_zone("Zone.system()");
    let dir = scratch("localtime-vm");
    let file = dir.join("prog.phg");
    std::fs::write(&file, &src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("run")
        .arg(&file)
        .env_remove("TZ")
        .env_remove("TZDIR")
        .output()
        .expect("phg runs");
    let vm = String::from_utf8_lossy(&out.stdout).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(vm.lines().count(), 14, "one line per instant: {vm}");
    agree_with_env("unset", &src, &[], &vm);
    agree_with_env("bare-colon", &src, &[("TZ", ":")], &vm);
}

#[test]
fn a_zone_it_cannot_read_throws_zone_error() {
    let src = print_zone("Zone.system()");
    let dir = fixtures();
    let empty = scratch("err-tzdir");
    let empty = empty.to_str().unwrap();
    // DEC-723: neither a file nor a rule. Only the exact bare names `UTC`, `GMT` and `UCT` read as
    // UTC (DEC-727); `utc` is still an error, and `EST5EDT` with no rule too (glibc applies a US rule).
    for name in ["Nowhere/Zone", "utc", "EST5EDT", "Etc/Zulu"] {
        agree_with_env(
            "noname",
            &src,
            &[("TZDIR", empty), ("TZ", name)],
            &format!("ZoneError: TZ is neither a zone file nor a TZ rule: {name}\n"),
        );
    }
    // A path that is not a regular file is never read (a device would never end).
    for path in ["/dev/zero", empty] {
        agree_with_env(
            "notfile",
            &src,
            &[("TZ", path)],
            &format!("ZoneError: TZ is neither a zone file nor a TZ rule: {path}\n"),
        );
    }
    // RFC 8536 MUSTs the reader checks (zoneinfo reads three of these anyway: KNOWN_ISSUES).
    for bad in [
        "truncated.tzif",
        "badindex.tzif",
        "badfooter.tzif",
        "badutoff.tzif",
        "unsorted.tzif",
        "nonewline.tzif",
        "badcounts.tzif",
    ] {
        let path = dir.join(bad);
        let path = path.to_str().unwrap();
        agree_with_env(
            "badfile",
            &src,
            &[("TZ", path)],
            &format!("ZoneError: not a valid zone file: {path}\n"),
        );
    }
}

#[test]
fn freeze_system_overrides_tz_until_unfrozen() {
    let src = program(
        r#"try {
  Instant t = Instant.ofEpochSeconds(1215000000);
  Zone.freezeSystem(Zone.fixed(Duration.minutes(330)));
  Output.printLine(t.at(Zone.system()).toIso());
  Zone.unfreezeSystem();
  Output.printLine(t.at(Zone.system()).toIso());
} catch (ZoneError e) { Output.printLine("ZoneError: {e.message}"); }"#,
    );
    let fat = fixtures().join("fat.tzif");
    agree_with_env(
        "freeze",
        &src,
        &[("TZ", fat.to_str().unwrap())],
        "2008-07-02T17:30:00+05:30\n2008-07-02T14:00:00+02:00\n",
    );
}

#[test]
fn posix_rules_read_as_zoneinfo_reads_them() {
    // Each expected list is zoneinfo's, from a footer-only file (see PARIS_RULE).
    let cases: &[(&str, &[&str])] = &[
        ("CET-1CEST,M3.5.0,M10.5.0/3", PARIS_RULE),
        (
            "AEST-10AEDT,M10.1.0,M4.1.0/3",
            &[
                "1906-08-17T06:26:40+10:00",
                "1938-04-25T08:13:19+10:00",
                "1938-04-25T08:13:20+10:00",
                "1970-01-01T11:00:00+11:00",
                "2001-09-09T11:46:39+10:00",
                "2001-09-09T11:46:40+10:00",
                "2004-11-09T22:33:20+11:00",
                "2008-01-11T08:20:00+11:00",
                "2008-07-02T22:00:00+10:00",
                "2026-03-29T11:59:59+11:00",
                "2026-03-29T12:00:00+11:00",
                "2026-10-25T11:59:59+11:00",
                "2026-10-25T12:00:00+11:00",
                "2100-01-01T11:00:00+11:00",
            ],
        ),
        (
            "<+0330>-3:30",
            &[
                "1906-08-16T23:56:40+03:30",
                "1938-04-25T01:43:19+03:30",
                "1938-04-25T01:43:20+03:30",
                "1970-01-01T03:30:00+03:30",
                "2001-09-09T05:16:39+03:30",
                "2001-09-09T05:16:40+03:30",
                "2004-11-09T15:03:20+03:30",
                "2008-01-11T00:50:00+03:30",
                "2008-07-02T15:30:00+03:30",
                "2026-03-29T04:29:59+03:30",
                "2026-03-29T04:30:00+03:30",
                "2026-10-25T04:29:59+03:30",
                "2026-10-25T04:30:00+03:30",
                "2100-01-01T03:30:00+03:30",
            ],
        ),
        (
            "<-03>3<-02>,M3.2.0/-2,M11.1.0/-1",
            &[
                "1906-08-16T18:26:40-02:00",
                "1938-04-24T20:13:19-02:00",
                "1938-04-24T20:13:20-02:00",
                "1969-12-31T21:00:00-03:00",
                "2001-09-08T23:46:39-02:00",
                "2001-09-08T23:46:40-02:00",
                "2004-11-09T08:33:20-03:00",
                "2008-01-10T18:20:00-03:00",
                "2008-07-02T10:00:00-02:00",
                "2026-03-28T22:59:59-02:00",
                "2026-03-28T23:00:00-02:00",
                "2026-10-24T22:59:59-02:00",
                "2026-10-24T23:00:00-02:00",
                "2099-12-31T21:00:00-03:00",
            ],
        ),
        (
            "EST5EDT4,0/0,J365/25",
            &[
                "1906-08-16T16:26:40-04:00",
                "1938-04-24T18:13:19-04:00",
                "1938-04-24T18:13:20-04:00",
                "1969-12-31T20:00:00-04:00",
                "2001-09-08T21:46:39-04:00",
                "2001-09-08T21:46:40-04:00",
                "2004-11-09T07:33:20-04:00",
                "2008-01-10T17:20:00-04:00",
                "2008-07-02T08:00:00-04:00",
                "2026-03-28T20:59:59-04:00",
                "2026-03-28T21:00:00-04:00",
                "2026-10-24T20:59:59-04:00",
                "2026-10-24T21:00:00-04:00",
                "2099-12-31T20:00:00-04:00",
            ],
        ),
        (
            "XYZ3ABC,J60/1,59/1",
            &[
                "1906-08-16T18:26:40-02:00",
                "1938-04-24T20:13:19-02:00",
                "1938-04-24T20:13:20-02:00",
                "1969-12-31T22:00:00-02:00",
                "2001-09-08T23:46:39-02:00",
                "2001-09-08T23:46:40-02:00",
                "2004-11-09T09:33:20-02:00",
                "2008-01-10T19:20:00-02:00",
                "2008-07-02T10:00:00-02:00",
                "2026-03-28T22:59:59-02:00",
                "2026-03-28T23:00:00-02:00",
                "2026-10-24T22:59:59-02:00",
                "2026-10-24T23:00:00-02:00",
                "2099-12-31T22:00:00-02:00",
            ],
        ),
    ];
    for (rule, expected) in cases {
        agree(
            &print_zone(&format!("Zone.rule(\"{rule}\")")),
            &lines(expected),
        );
    }
}

#[test]
fn malformed_rules_and_offsets_throw_zone_error() {
    let rules = [
        "",
        "CE-1",
        "CET",
        "CET-25",
        "CET24",
        "CET-24",
        "CET-1CEST-24,M3.5.0,M10.5.0/3",
        "CET-1:60",
        "CET-1CEST",
        "CET-1CEST,M3.5.0",
        "CET-1CEST,M13.5.0,M10.5.0/3",
        "CET-1CEST,M3.6.0,M10.5.0",
        "CET-1CEST,M3.5.7,M10.5.0",
        "CET-1CEST,J0,J365",
        "CET-1CEST,366,0",
        "CET-1CEST,M3.5.0/168,M10.5.0",
        "CET-1CEST,M3.5.0,M10.5.0x",
        "<AB>-1",
        "<+01-1",
        "CÉT-1",
    ];
    let mut body = String::new();
    let mut expected = String::new();
    for r in rules {
        body.push_str(&format!(
            "try {{ Zone z = Zone.rule(\"{r}\"); Output.printLine(\"accepted {r}\"); }} catch (ZoneError e) {{ Output.printLine(e.message); }}\n"
        ));
        expected.push_str(&format!("not a TZ rule: {r}\n"));
    }
    for (ms, ok) in [
        (86_400_000, false),
        (-86_400_000, false),
        (1_500, false),
        (86_399_000, true),
        (-30_000, true),
    ] {
        body.push_str(&format!(
            "try {{ Zone z = Zone.fixed(Duration.milliseconds({ms})); Output.printLine(Instant.ofEpochSeconds(0).at(z).toIso()); }} catch (ZoneError e) {{ Output.printLine(e.message); }}\n"
        ));
        expected.push_str(if ok {
            ""
        } else {
            "a fixed offset is whole seconds, less than 24 hours either way\n"
        });
        if ok {
            expected.push_str(if ms > 0 {
                "1970-01-01T23:59:59+23:59:59\n"
            } else {
                "1969-12-31T23:59:30-00:00:30\n"
            });
        }
    }
    agree(&program(&body), &expected);
}

#[test]
fn offset_date_time_reads_the_local_calendar_and_moves_by_durations() {
    let src = program(
        r#"try {
  Zone paris = Zone.rule("CET-1CEST,M3.5.0,M10.5.0/3");
  OffsetDateTime a = Instant.ofEpochSeconds(1774745999).at(paris);
  Output.printLine("{a.toIso()} {a.year()} {a.month()} {a.day()} {a.hour()} {a.minute()} {a.second()} {a.dayOfWeek()}");
  Output.printLine("{a.date().toString()} {a.offset().toMilliseconds()} {a.toInstant().epochSeconds()}");
  // A duration keeps the offset, as Python's aware datetime + timedelta does; at() reads it again.
  OffsetDateTime b = a.plus(Duration.seconds(1));
  Output.printLine("{b.toIso()} {b.at(paris).toIso()}");
  Output.printLine("{b.minus(Duration.days(1)).toIso()} {b.durationSince(a).toMilliseconds()}");
  Output.printLine("{a.isBefore(b)} {b.isAfter(a)} {a.compareTo(b)} {b.compareTo(a)} {a.compareTo(a.at(paris))}");
  // The local day of a pre-1970 instant is floored, not truncated.
  OffsetDateTime c = Instant.ofEpochMilliseconds(-1).at(Zone.fixed(Duration.hours(-5)));
  Output.printLine("{c.toIso()} {c.date().toString()} {c.hour()}");
  OffsetDateTime d = Instant.ofEpochSeconds(0).at(Zone.fixed(Duration.minutes(-30)));
  Output.printLine("{d.toIso()} {d.at(Zone.fixed(Duration.hours(14))).toIso()}");
} catch (ZoneError e) { Output.printLine("ZoneError: {e.message}"); }"#,
    );
    agree(
        &src,
        "2026-03-29T01:59:59+01:00 2026 3 29 1 59 59 7\n\
         2026-03-29 3600000 1774745999\n\
         2026-03-29T02:00:00+01:00 2026-03-29T03:00:00+02:00\n\
         2026-03-28T02:00:00+01:00 1000\n\
         true true -1 1 0\n\
         1969-12-31T18:59:59-05:00 1969-12-31 18\n\
         1969-12-31T23:30:00-00:30 1970-01-01T14:00:00+14:00\n",
    );
}

#[test]
fn offset_date_time_parses_what_isoformat_writes_and_nothing_else() {
    let good = [
        (
            "2026-12-07T21:00:00+01:00",
            "2026-12-07T21:00:00+01:00 1796673600",
        ),
        (
            "2026-12-07T21:00:00Z",
            "2026-12-07T21:00:00+00:00 1796677200",
        ),
        (
            "2026-12-07T21:00:00-00:00",
            "2026-12-07T21:00:00+00:00 1796677200",
        ),
        (
            "1911-03-11T00:00:00+00:09:21",
            "1911-03-11T00:00:00+00:09:21 -1855958961",
        ),
        (
            "2024-02-29T23:59:59-23:59",
            "2024-02-29T23:59:59-23:59 1709337539",
        ),
        (
            "0001-01-01T00:00:00+00:00",
            "0001-01-01T00:00:00+00:00 -62135596800",
        ),
    ];
    let bad = [
        "2026-12-07T21:00:00",
        "2026-12-07 21:00:00+01:00",
        "2026-12-07t21:00:00+01:00",
        "2026-12-07T21:00:00z",
        "2026-12-07T21:00:00.5+01:00",
        "2026-12-07T21:00+01:00",
        "2026-1-07T21:00:00+01:00",
        "2026-12-07T21:00:00+0100",
        "2026-12-07T21:00:00+1:00",
        "2026-12-07T21:00:00+24:00",
        "2026-12-07T21:00:00+01:60",
        "2026-12-07T21:00:00+01:00:60",
        "2026-12-07T21:00:00+01:00:",
        "2026-12-07T24:00:00+01:00",
        "2026-12-07T21:60:00+01:00",
        "2026-12-07T21:00:60+01:00",
        "2026-02-29T21:00:00+01:00",
        "2026-13-07T21:00:00+01:00",
        "0000-12-07T21:00:00+01:00",
        "+026-12-07T21:00:00+01:00",
        "2026-12-07T21:00:00+01:00 ",
        "2026-12-07T2١:00:00+01:00",
        "20/6-12-07T21:00:00+01:00",
        "2026-1/-07T21:00:00+01:00",
        "",
    ];
    let mut body = String::new();
    let mut expected = String::new();
    for (s, out) in good {
        body.push_str(&format!(
            "if (var p = OffsetDateTime.parse(\"{s}\")) {{ Output.printLine(\"{{p.toIso()}} {{p.toInstant().epochSeconds()}}\"); }} else {{ Output.printLine(\"null {s}\"); }}\n"
        ));
        expected.push_str(&format!("{out}\n"));
    }
    for s in bad {
        body.push_str(&format!(
            "if (var p = OffsetDateTime.parse(\"{s}\")) {{ Output.printLine(\"accepted {s}\"); }} else {{ Output.printLine(\"null\"); }}\n"
        ));
        expected.push_str("null\n");
    }
    agree(&program(&body), &expected);
}
