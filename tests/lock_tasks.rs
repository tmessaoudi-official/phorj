//! `FileSystem.withLock` when the lock is already held inside the same program. All green tasks share
//! one OS thread, so a task that waited in the OS lock call stopped the very task it waited for and
//! the program hung for ever; and one task asking twice for the same lock hung on every leg.
//!
//! A second task waits while the others go on; a lock the program itself can never release while the
//! caller waits is a typed error. Every case runs the shipped binary under a deadline, so a hang is a
//! failure and not a stuck suite. Concurrency has no PHP leg (Invariant 14); the cases without
//! `spawn` run on it too.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const HEAD: &str = "package Main;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
";

const LEGS: [Option<&str>; 2] = [None, Some("--tree-walker")];

/// A folder of its own for one case on one leg.
fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phorj-lock-tasks-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d.canonicalize().expect("canonical temp dir")
}

/// Write the program (`{dir}` in it is its folder) and start `phg run` on it.
fn start(d: &Path, src: &str, leg: Option<&str>) -> Child {
    let file = d.join("main.phg");
    std::fs::write(&file, source(d, src)).expect("write program");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_phg"));
    cmd.arg("run").args(leg).arg(&file);
    piped(cmd)
}

fn source(d: &Path, src: &str) -> String {
    format!("{HEAD}{}", src.replace("{dir}", &d.display().to_string()))
}

fn piped(mut cmd: Command) -> Child {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start")
}

/// The program's (stdout, stderr, exit code); a program still running after 30 s hangs.
fn finish(mut child: Child, what: &str) -> (String, String, Option<i32>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().expect("try_wait").is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("{what}: hangs");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = child.wait_with_output().expect("output");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code(),
    )
}

/// Both native legs print `stdout` and end with `code`; the stderr of each comes back.
fn both(tag: &str, src: &str, stdout: &str, code: i32) -> [String; 2] {
    LEGS.map(|leg| {
        let what = format!("{tag} on {}", leg.unwrap_or("vm"));
        let d = dir(&format!("{tag}{}", leg.unwrap_or("-vm")));
        let (out, err, rc) = finish(start(&d, src, leg), &what);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(out, stdout, "{what}\nstderr: {err}");
        assert_eq!(rc, Some(code), "{what}\nstderr: {err}");
        assert!(
            !err.contains("__phorj_"),
            "{what}: a sentinel leaked: {err}"
        );
        err
    })
}

/// [`both`], and the transpiled PHP does the same.
fn three(tag: &str, src: &str, stdout: &str, code: i32) {
    both(tag, src, stdout, code);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let found = Command::new(&php)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !found {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP {tag} php leg: php not found, set PHORJ_REQUIRE_PHP=1 to require it");
        return;
    }
    let d = dir(&format!("{tag}-php"));
    let code_php = phorj::cli::cmd_transpile(&source(&d, src)).expect("transpiles");
    let file = d.join("main.php");
    std::fs::write(&file, code_php).expect("write php");
    let mut cmd = Command::new(&php);
    cmd.args(["-d", "display_errors=1"]).arg(&file);
    let (out, err, rc) = finish(piped(cmd), &format!("{tag} on php"));
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(
        (out.as_str(), rc),
        (stdout, Some(code)),
        "{tag} on php: {err}"
    );
}

/// A task that holds the lock until something arrives on its channel.
const HOLD: &str = r#"
function hold(string p, string name, Channel<int> go): int {
  try {
    return FileSystem.withLock(p, function(): int throws FileSystemError {
      Output.printLine("{name} in");
      int n = go.receive();
      Output.printLine("{name} out");
      return n;
    });
  } catch (FileSystemError e) { Output.printLine("{name}: {e.message}"); return -1; }
}
function plain(string text): int { Output.printLine(text); return 0; }
"#;

/// The waiting tasks take the lock in the order they asked, and a task that wants no lock runs
/// meanwhile.
#[test]
fn tasks_wait_for_a_lock_in_turn_while_the_others_run() {
    let src = format!(
        r#"{HOLD}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  string p = "{{dir}}/l";
  Channel<int> a = Channel.create();
  Channel<int> b = Channel.create();
  Channel<int> c = Channel.create();
  Task<int> ta = spawn hold(p, "a", a);
  Task<int> tb = spawn hold(p, "b", b);
  Task<int> tc = spawn hold(p, "c", c);
  Task<int> late = spawn plain("another task runs"); discard late.join();
  c.send(3);
  b.send(2);
  a.send(1);
  Output.printLine("{{ta.join()}} {{tb.join()}} {{tc.join()}}");
  Task<int> td = spawn hold(p, "d", a);
  a.send(4);
  Output.printLine("free again: {{td.join()}}");
}}
"#
    );
    both(
        "turn",
        &src,
        "a in\nanother task runs\na out\nb in\nb out\nc in\nc out\n1 2 3\nd in\nd out\nfree again: 4\n",
        0,
    );
}

/// The holder's closure throws: the lock goes to the waiting task all the same.
#[test]
fn a_throw_in_the_holder_hands_the_lock_on() {
    let src = r#"
function bad(string p, Channel<int> go): int {
  try {
    return FileSystem.withLock(p, function(): int throws FileSystemError { discard go.receive(); discard FileSystem.readText("{dir}/none")?; return 1; });
  } catch (FileSystemError e) { Output.printLine("the holder threw"); return -1; }
}
function next(string p): int {
  try { return FileSystem.withLock(p, function(): int throws FileSystemError { return 2; }); }
  catch (FileSystemError e) { return -2; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  string p = "{dir}/l";
  Channel<int> go = Channel.create();
  Task<int> t = spawn bad(p, go);
  Task<int> u = spawn next(p);
  Task<int> late = spawn next("{dir}/other"); discard late.join();
  go.send(1);
  Output.printLine("{t.join()} {u.join()}");
}
"#;
    both("throw", src, "the holder threw\n-1 2\n", 0);
}

/// `tryWithLock` in another task answers at once, and cannot take the lock past a task in line.
#[test]
fn try_with_lock_in_another_task_does_not_wait() {
    let src = format!(
        r#"{HOLD}
function attempt(string p): string {{
  try {{
    Option<int> got = FileSystem.tryWithLock(p, function(): int throws FileSystemError {{ return 7; }});
    return match (got) {{ Option.Some(v) => "took it", Option.None() => "busy" }};
  }} catch (FileSystemError e) {{ return e.message; }}
}}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  string p = "{{dir}}/l";
  Channel<int> a = Channel.create();
  Channel<int> b = Channel.create();
  Task<int> ta = spawn hold(p, "a", a);
  Task<int> tb = spawn hold(p, "b", b);
  Output.printLine((spawn attempt(p)).join());
  a.send(1);
  discard ta.join();
  Output.printLine(attempt(p));
  b.send(2);
  discard tb.join();
  Output.printLine(attempt(p));
}}
"#
    );
    both(
        "try",
        &src,
        "a in\nbusy\na out\nb in\nbusy\nb out\ntook it\n",
        0,
    );
}

/// The holder releases the lock and asks for it again at once, before the task in line has run: the
/// task in line comes first.
#[test]
fn a_released_lock_goes_to_the_task_in_line_first() {
    let src = r#"
function greedy(string p, Channel<int> go): int {
  try {
    discard FileSystem.withLock(p, function(): int throws FileSystemError { Output.printLine("a in"); return go.receive(); });
    Option<int> got = FileSystem.tryWithLock(p, function(): int throws FileSystemError { return 7; });
    Output.printLine(match (got) { Option.Some(v) => "took it", Option.None() => "busy" });
    return FileSystem.withLock(p, function(): int throws FileSystemError { Output.printLine("a again"); return 1; });
  } catch (FileSystemError e) { Output.printLine(e.message); return -1; }
}
function next(string p): int {
  try { return FileSystem.withLock(p, function(): int throws FileSystemError { Output.printLine("b in"); return 2; }); }
  catch (FileSystemError e) { Output.printLine(e.message); return -1; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  string p = "{dir}/l";
  Channel<int> go = Channel.create();
  Task<int> a = spawn greedy(p, go);
  Task<int> b = spawn next(p);
  Task<int> late = spawn next("{dir}/other");
  discard late.join();
  go.send(1);
  Output.printLine("{a.join()} {b.join()}");
}
"#;
    both("line", src, "a in\nb in\nbusy\nb in\na again\n1 2\n", 0);
}

/// The holder waits for the task that waits for its lock: every task is blocked, which is the usual
/// deadlock fault.
#[test]
fn a_holder_that_joins_the_waiting_task_is_a_deadlock() {
    let src = r#"
function take(string p): int {
  try { return FileSystem.withLock(p, function(): int throws FileSystemError { return 1; }); }
  catch (FileSystemError e) { return -1; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  string p = "{dir}/l";
  try {
    discard FileSystem.withLock(p, function(): int throws FileSystemError { return (spawn take(p)).join(); });
  } catch (FileSystemError e) { Output.printLine(e.message); }
}
"#;
    for err in both("deadlock", src, "", 1) {
        assert!(err.contains("deadlock: all tasks are blocked"), "{err}");
    }
}

const NESTED: &str = r#"
function nested(string outer, string inner): string {
  try {
    return FileSystem.withLock(outer, function(): string throws FileSystemError {
      try { return FileSystem.withLock(inner, function(): string throws FileSystemError { return "inner ran"; }); }
      catch (FileSystemError e) { return e.message; }
    });
  } catch (FileSystemError e) { return "outer: {e.message}"; }
}
"#;

/// One task asks twice for the same lock: a typed error on every leg, the outer lock kept and then
/// released.
#[test]
fn asking_twice_for_the_same_lock_is_a_typed_error() {
    let message = "Core.FileSystemModule.withLock: `l`: this program already holds the lock and cannot release it while it waits";
    let body = r#"
  Output.printLine(String.replace(nested("{dir}/l", "{dir}/l"), "{dir}/", ""));
  Output.printLine(nested("{dir}/l", "{dir}/other"));
  Output.printLine(nested("{dir}/other", "{dir}/l"));
"#;
    let expected = format!("{message}\ninner ran\ninner ran\n");
    let sync = format!("import Core.String;\n{NESTED}#[Entry(kind: EntryKind.Cli)] function main(): void {{{body}}}\n");
    three("nested", &sync, &expected, 0);
    // The same in a task, another task being there to run.
    let tasks = format!(
        "import Core.String;\n{NESTED}function other(): int {{ return 1; }}\nfunction work(): int {{{body}  return 1; }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Task<int> t = spawn work(); Task<int> late = spawn other(); discard late.join(); discard t.join(); }}\n"
    );
    both("nested-task", &tasks, &expected, 0);
}

/// A second name of the same file is the same lock.
#[cfg(unix)]
#[test]
fn a_link_to_the_lock_file_is_the_same_lock() {
    let src = format!(
        "import Core.String;\n{NESTED}#[Entry(kind: EntryKind.Cli)] function main(): void {{
  Output.printLine(\"{{String.contains(nested(\"{{dir}}/l\", \"{{dir}}/hard\"), \"already holds\")}}\");
  Output.printLine(\"{{String.contains(nested(\"{{dir}}/l\", \"{{dir}}/soft\"), \"already holds\")}}\");
}}\n"
    );
    for leg in LEGS {
        let d = dir(&format!("link{}", leg.unwrap_or("-vm")));
        std::fs::write(d.join("l"), b"").unwrap();
        std::fs::hard_link(d.join("l"), d.join("hard")).unwrap();
        std::os::unix::fs::symlink(d.join("l"), d.join("soft")).unwrap();
        let (out, err, rc) = finish(start(&d, &src, leg), "link");
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!((out.as_str(), rc), ("true\ntrue\n", Some(0)), "{err}");
    }
}

const HANDLER: &str = r#"
function last(string p): void {
  try { discard FileSystem.withLock(p, function(): int throws FileSystemError { return 0; }); Output.printLine("the handler ran it"); }
  catch (FileSystemError e) { Output.printLine("the handler was told"); }
}
"#;

/// `Runtime.exit` inside the lock ends the program with the lock held. A shutdown handler that asks
/// for the same lock is told so on every leg; it cannot wait for a program that is over.
#[test]
fn a_shutdown_handler_does_not_wait_for_a_lock_the_program_kept() {
    let hold = r#"    discard FileSystem.withLock(p, function(): int throws FileSystemError { Runtime.exit(3); });
"#;
    let sync = format!(
        "import Core.Runtime;\n{HANDLER}#[Entry(kind: EntryKind.Cli)] function main(): void {{
  string p = \"{{dir}}/l\";
  Runtime.onShutdown(function(): void {{ last(p); }});
  try {{\n{hold}  }} catch (FileSystemError e) {{ Output.printLine(\"no\"); }}
}}\n"
    );
    three("exit", &sync, "the handler was told\n", 3);
    let tasks = format!(
        "import Core.Runtime;\n{HANDLER}function work(string p): int {{
  try {{\n{hold}  }} catch (FileSystemError e) {{ Output.printLine(\"no\"); }}
  return 0;
}}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  string p = \"{{dir}}/l\";
  Runtime.onShutdown(function(): void {{ last(p); }});
  Runtime.onShutdown(function(): void {{ last(\"{{dir}}/free\"); }});
  Task<int> t = spawn work(p);
  Task<int> u = spawn work(p);
  discard t.join(); discard u.join();
}}\n"
    );
    both(
        "exit-task",
        &tasks,
        "the handler was told\nthe handler ran it\n",
        3,
    );
}

/// Another PROCESS holds the lock (this one): the task waits, the others go on, and the task takes
/// the lock once it is free, both while another task runs and when nothing else is left to run.
#[test]
fn a_lock_held_by_another_process_leaves_the_other_tasks_running() {
    let src = r#"
function take(string p): int {
  try { return FileSystem.withLock(p, function(): int throws FileSystemError { return 5; }); }
  catch (FileSystemError e) { Output.printLine(e.message); return -1; }
}
function one(): int { return 1; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try {
    Task<int> t = spawn take("{dir}/l");
    Task<int> u = spawn take("{dir}/l");
    Task<int> late = spawn one(); discard late.join();
    FileSystem.writeText("{dir}/ran", "");
    Output.printLine("{t.join() + u.join()}");
  } catch (FileSystemError e) { Output.printLine(e.message); }
}
"#;
    for leg in LEGS {
        let what = format!("outside {}", leg.unwrap_or("vm"));
        let d = dir(&format!("outside{}", leg.unwrap_or("-vm")));
        let held = std::fs::File::create(d.join("l")).expect("lock file");
        held.lock().expect("lock");
        let mut child = start(&d, src, leg);
        let deadline = Instant::now() + Duration::from_secs(30);
        while !d.join("ran").exists() {
            if Instant::now() > deadline {
                let _ = child.kill();
                panic!("{what}: the other tasks do not run while one waits");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(60));
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "{what}: the lock is held, so the program waits"
        );
        held.unlock().expect("unlock");
        let (out, err, rc) = finish(child, &what);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!((out.as_str(), rc), ("10\n", Some(0)), "{what}: {err}");
    }
}
