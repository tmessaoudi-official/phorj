//! PERF-LIST-APPEND-QUADRATIC, the value half. `xs = List.append(xs, v)` and its siblings reuse the
//! storage of `xs` when nothing else holds it. Every program here holds the collection a second time
//! before the write (another local, a field, a map value, a captured variable, a parameter, a
//! `finally`), so a reuse that looks at too little shows as a changed alias. The expected text is
//! pinned on every leg: VM with and without the JIT, tree-walker, transpiled PHP.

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
        eprintln!("SKIP update-in-place php leg: php not found; set PHORJ_REQUIRE_PHP=1");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        return None;
    }
    Some(cand)
}

fn stdout(cmd: &mut Command, leg: &str) -> String {
    let out = cmd.output().expect("the leg starts");
    assert!(
        out.status.success(),
        "{leg}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 output")
}

/// `imports` and `body` as a program: every leg prints `expected`.
fn every_leg(name: &str, imports: &str, body: &str, expected: &str) {
    let dir = std::env::temp_dir().join(format!("phorj-update-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    let src = format!(
        "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n{imports}\n{body}"
    );
    std::fs::write(&file, src).expect("write the program");
    for flags in [&[][..], &["--no-jit"], &["--tree-walker"]] {
        let got = stdout(
            Command::new(BIN).arg("run").args(flags).arg(&file),
            &format!("{name} {flags:?}"),
        );
        assert_eq!(got, expected, "{name} {flags:?}");
    }
    let php = stdout(Command::new(BIN).arg("transpile").arg(&file), name);
    if let Some(bin) = php_bin() {
        let out = dir.join("main.php");
        std::fs::write(&out, php).expect("write the php");
        let got = stdout(
            Command::new(bin)
                .args(["-n", "-d", "display_errors=1"])
                .arg(&out),
            &format!("{name} php"),
        );
        assert_eq!(got, expected, "{name} php");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const LISTS: &str = r#"
function show(List<int> xs): string {
    mutable string s = "";
    for (int x in xs) { s = s + "{x},"; }
    return s;
}
class Box {
    public static mutable List<int> all = [0];
    constructor(public mutable List<int> items) {}
    function add(int x): void { this.items = List.append(this.items, x); }
}
class Loud {
    private mutable List<int> held = [1];
    List<int> items {
        get => this.held;
        set(List<int> next) { Output.printLine("{show(this.held)} -> {show(next)}"); this.held = next; }
    }
}
function grow(List<int> given): List<int> {
    mutable List<int> xs = given;
    mutable int i = 0;
    while (i < 3) { xs = List.append(xs, i); i = i + 1; }
    return xs;
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    mutable List<int> xs = [1, 2];
    List<int> kept = xs;
    xs = List.append(xs, 3);
    xs = List.append(xs, 4);
    Output.printLine("local {show(xs)} {show(kept)}");
    xs = xs.append(5).append(6);
    List<int> later = xs;
    xs = List.append(xs, List.length(xs));
    xs = xs.append(7).append(xs[0]);
    Output.printLine("chain {show(xs)} {show(later)}");
    xs = List.concat(xs, xs);
    Output.printLine("twice {show(xs)} {show(later)}");
    // The second argument reads the list the first one is made from.
    mutable List<int> self = [1];
    self = List.concat(List.append(self, 2), self);
    Output.printLine("self {show(self)}");
    xs = List.take(xs, 4);
    List<int> four = xs;
    xs = List.drop(xs, 1);
    xs = List.slice(xs, 0, -1);
    Output.printLine("ends {show(xs)} {show(four)}");
    Box a = new Box(kept);
    Box b = new Box(a.items);
    a.add(9);
    a.add(10);
    List<int> held = a.items;
    a.add(11);
    Output.printLine("field {show(a.items)} {show(b.items)} {show(held)} {show(kept)}");
    List<int> first = Box.all;
    Box.all = List.append(Box.all, 1);
    Box.all = List.append(Box.all, 2);
    Output.printLine("static {show(Box.all)} {show(first)}");
    Loud loud = new Loud();
    loud.items = List.append(loud.items, 2);
    mutable Map<string, List<int>> m = ["a" => [1], "b" => kept];
    Map<string, List<int>> before = m;
    m["a"] = List.append(m["a"], 2);
    m["a"] = List.append(m["a"], 3);
    m["b"] = List.append(m["b"], 4);
    m["b"] = List.append(m["a"], 5);
    Output.printLine("value {show(m["a"])} {show(m["b"])} {show(before["a"])} {show(before["b"])} {show(kept)}");
    mutable List<List<int>> rows = [[1], [2]];
    rows[0] = List.append(rows[0], 5);
    rows[1] = List.append(rows[0], 6);
    Output.printLine("row {show(rows[0])} {show(rows[1])}");
    mutable List<int> seen = [1];
    var read = function(): int => List.length(seen);
    seen = List.append(seen, 2);
    seen = List.append(seen, read());
    Output.printLine("capture {show(seen)}");
    List<int> given = [8];
    List<int> grown = grow(given);
    Output.printLine("parameter {show(given)} {show(grown)}");
}
"#;

#[test]
fn an_updated_list_never_changes_another_binding() {
    every_leg(
        "lists",
        "import Core.List;",
        LISTS,
        "local 1,2,3,4, 1,2,\n\
         chain 1,2,3,4,5,6,6,7,1, 1,2,3,4,5,6,\n\
         twice 1,2,3,4,5,6,6,7,1,1,2,3,4,5,6,6,7,1, 1,2,3,4,5,6,\n\
         self 1,2,1,\n\
         ends 2,3, 1,2,3,4,\n\
         field 1,2,9,10,11, 1,2, 1,2,9,10, 1,2,\n\
         static 0,1,2, 0,\n\
         1, -> 1,2,\n\
         value 1,2,3, 1,2,3,5, 1, 1,2, 1,2,\n\
         row 1,5, 1,5,6,\n\
         capture 1,2,1,\n\
         parameter 8, 8,0,1,2,\n",
    );
}

/// The value being appended fails: the list must still be there for the `catch` and the `finally`.
#[test]
fn a_failing_argument_leaves_the_list_as_it_was() {
    every_leg(
        "throws",
        "import Core.List;",
        r#"
class StopError implements Error { constructor(public string message) {} }
function next(int i): int throws StopError {
    if (i == 3) { throw new StopError("at {i}"); }
    return i;
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    mutable List<int> xs = [0];
    mutable int i = 1;
    try {
        while (true) { xs = List.append(xs, next(i)); i = i + 1; }
    } catch (StopError e) {
        Output.printLine("{e.message} {List.length(xs)}");
    } finally {
        xs = List.append(xs, 9);
        Output.printLine("{List.length(xs)} {xs[2]} {xs[3]}");
    }
}
"#,
        "at 3 3\n4 2 9\n",
    );
}

/// The native itself fails, after its argument was taken out of the variable: the `finally` still reads
/// the list. No public native of this kind can fail, so the prelude's kernel is called (native legs
/// only: its PHP form expects an index in range).
#[test]
fn a_failing_native_leaves_the_list_as_it_was() {
    let file = std::env::temp_dir().join(format!("phorj-update-fault-{}.phg", std::process::id()));
    std::fs::write(
        &file,
        "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
         import Core.List;\nimport Core.Native.List as Kernel;\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { mutable List<int> xs = [1, 2, 3]; \
         try { xs = Kernel.removeAt(xs, 9); } finally { Output.printLine(\"then {List.length(xs)}\"); } }",
    )
    .expect("write the program");
    for flags in [&[][..], &["--no-jit"], &["--tree-walker"]] {
        let out = Command::new(BIN)
            .arg("run")
            .args(flags)
            .arg(&file)
            .output()
            .expect("the leg starts");
        let (text, err) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert_eq!(text, "then 3\n", "{flags:?}: {err}");
        assert!(err.contains("list index out of range"), "{flags:?}: {err}");
    }
    let _ = std::fs::remove_file(&file);
}

const TABLES: &str = r#"
function show(Map<string, int> m): string {
    mutable string s = "";
    for (string k, int v in m) { s = s + "{k}={v},"; }
    return s;
}
function names(Set<string> xs): string {
    mutable string s = "";
    for (string x in xs) { s = s + "{x},"; }
    return s;
}
class Reg {
    constructor(public mutable Map<string, int> held) {}
    function put(string k, int v): void { this.held = Map.set(this.held, k, v); }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    mutable Map<string, int> m = ["a" => 1, "b" => 2];
    Map<string, int> kept = m;
    m = Map.set(m, "c", 3);
    m = Map.set(m, "a", 9);
    Map<string, int> later = m;
    m = Map.remove(m, "b");
    m = Map.set(m, "b", 4);
    m = Map.remove(m, "nothing");
    Output.printLine("local {show(m)} {show(kept)} {show(later)}");
    m = Map.merge(m, ["a" => 0, "z" => 7]);
    m = Map.union(m, ["a" => 5, "y" => 6]);
    Output.printLine("merged {show(m)} {show(later)}");
    Reg r = new Reg(kept);
    r.put("d", 4);
    Map<string, int> held = r.held;
    r.put("e", 5);
    Output.printLine("field {show(r.held)} {show(held)} {show(kept)}");
    mutable Set<string> s = Set.of(["x", "y", "x"]);
    Set<string> before = s;
    s = Set.add(s, "z");
    s = Set.add(s, "x");
    s = Set.remove(s, "y");
    s = Set.union(s, before);
    Output.printLine("set {names(s)} {names(before)}");
    mutable Map<int, string> big = [0 => "v0"];
    mutable int i = 1;
    while (i < 60) { big[i * 1024] = "v{i}"; i = i + 1; }
    Map<int, string> all = big;
    i = 0;
    while (i < 60) { if (i % 4 != 1) { big = Map.remove(big, i * 1024); } i = i + 1; }
    big[1024] = "changed";
    big[-1] = "last";
    mutable string line = "";
    for (int k, string v in big) { line = line + "{k / 1024}:{v} "; }
    Output.printLine("{line}{Map.size(all)} {all[1024]} {Map.has(big, 2048)} {Map.has(all, 2048)}");
    Output.printLine("{big == Map.set(big, -1, "last")} {all == big}");
}
"#;

#[test]
fn an_updated_map_or_set_never_changes_another_binding() {
    every_leg(
        "tables",
        "import Core.Map;\nimport Core.Set;",
        TABLES,
        "local a=9,c=3,b=4, a=1,b=2, a=9,b=2,c=3,\n\
         merged a=0,c=3,b=4,z=7,y=6, a=9,b=2,c=3,\n\
         field a=1,b=2,d=4,e=5, a=1,b=2,d=4, a=1,b=2,\n\
         set x,z,y, x,y,\n\
         1:changed 5:v5 9:v9 13:v13 17:v17 21:v21 25:v25 29:v29 33:v33 37:v37 41:v41 45:v45 49:v49 53:v53 57:v57 0:last 60 v1 false true\n\
         true false\n",
    );
}

const STRINGS: &str = r#"
class Log {
    static mutable string all = "";
    constructor(public mutable string text) {}
    function add(string more): void {
        this.text = this.text + more;
        Log.all = Log.all + this.text;
    }
    static function seen(): string { return Log.all; }
}
function grow(string seed, int n): string {
    mutable string s = seed;
    mutable string kept = s;
    mutable int i = 0;
    while (i < n) {
        s = s + "[{i} of {n} and a constant part longer than twenty-two bytes]";
        if (i == 1) { kept = s; }
        s = s + "é{i}" + kept;
        s = "{s}!{0 - i}";
        i = i + 1;
    }
    return "{s}|{kept}";
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(grow("the seed, itself longer than twenty-two bytes", 3));
    Output.printLine(grow("", 2));
    mutable string s = "abcdefghijklmnopqrstuvwxyz";
    string first = s;
    s = s + s;
    List<string> held = [s];
    s = s + s + first;
    s = "{s}{s}";
    Output.printLine("{s} {first} {held[0]}");
    Log log = new Log("a log line longer than twenty-two bytes");
    string before = log.text;
    log.add(" one");
    string middle = log.text;
    log.add(" two");
    Output.printLine("{before}|{middle}|{log.text}|{Log.seen()}");
    mutable Map<string, string> named = ["a" => "named: a string past the inline size"];
    Map<string, string> was = named;
    named["a"] = named["a"] + " one";
    string one = named["a"];
    named["a"] = "{named["a"]} two";
    Output.printLine("{was["a"]}|{one}|{named["a"]}");
    mutable int rounds = 0;
    mutable string last = "";
    while (rounds < 2000) { last = grow("s", 2); rounds = rounds + 1; }
    Output.printLine(last);
}
"#;

/// What `grow` in [`STRINGS`] returns, built the slow way.
fn grown(seed: &str, n: i64) -> String {
    let mut s = seed.to_string();
    let mut kept = s.clone();
    for i in 0..n {
        let part = format!("[{i} of {n} and a constant part longer than twenty-two bytes]");
        s = [s.as_str(), &part].concat();
        if i == 1 {
            kept = s.clone();
        }
        s = format!("{s}é{i}{kept}!{}", -i);
    }
    format!("{s}|{kept}")
}

/// PERF-LOSS-STRAPPEND and its siblings: a string that grows in place is held elsewhere too.
#[test]
fn a_grown_string_never_changes_another_binding() {
    let abc = "abcdefghijklmnopqrstuvwxyz";
    let log = "a log line longer than twenty-two bytes";
    let named = "named: a string past the inline size";
    let lines = [
        grown("the seed, itself longer than twenty-two bytes", 3),
        grown("", 2),
        format!("{} {abc} {abc}{abc}", abc.repeat(10)),
        format!("{log}|{log} one|{log} one two|{log} one{log} one two"),
        format!("{named}|{named} one|{named} one two"),
        grown("s", 2),
    ];
    every_leg("strings", "", STRINGS, &(lines.join("\n") + "\n"));
}

/// PERF-DEQUE-PRIORITYQUEUE: the storage behind a `Deque` is not its contents. A walk of 3000 calls
/// beside a plain list, then `==`, `toList()` and `Debug.dump`, which must not show it; and the order in
/// which a `PriorityQueue` gives equal priorities back.
const QUEUES: &str = r#"
function mix(int seed): int { return (seed * 1103 + 12345) % 100003; }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    // A plain list does the same work beside the deque: every state must agree.
    List<int> seedList = [1, 2, 3];
    Deque<int> d = new Deque(seedList);
    mutable List<int> m = seedList;
    mutable int r = 7;
    mutable int bad = 0;
    mutable int emptyPops = 0;
    for (int i in 0..3000) {
        r = mix(r);
        int what = r % 10;
        // Grow, then shrink, then grow again, so that every form meets every fill.
        bool grow = (i / 500) % 2 == 0;
        if (what < 2 || (grow && what < 4)) { d.pushBack(i); m = List.append(m, i); }
        else if (what < 3 || (grow && what < 7)) { d.pushFront(i); m = List.concat([i], m); }
        else if (what < 8 || (!grow && what < 9)) {
            int x = d.popFront() ?? -1;
            if (x == -1) { emptyPops = emptyPops + 1; }
            if (x != (List.first(m) ?? -1)) { bad = bad + 1; }
            m = List.drop(m, 1);
        } else {
            int x = d.popBack() ?? -1;
            if (x != (List.last(m) ?? -1)) { bad = bad + 1; }
            m = List.take(m, List.length(m) - 1);
        }
        if (d.size() != List.length(m) || d.isEmpty() != List.isEmpty(m)) { bad = bad + 1; }
        if ((d.peekFront() ?? -1) != (List.first(m) ?? -1) || (d.peekBack() ?? -1) != (List.last(m) ?? -1)) { bad = bad + 1; }
        if (i % 50 == 0) {
            if (d.toList() != m || !(d == new Deque(m)) || d != new Deque(m)) { bad = bad + 1; }
            Deque<int> other = new Deque(List.append(m, 1));
            if (d == other) { bad = bad + 1; }
        }
    }
    Output.printLine("bad {bad} size {d.size()} empty pops {emptyPops > 0} seed {List.length(seedList)}");

    Deque<string> s = new Deque(["a", "b", "c"]);
    discard s.popFront();
    s.pushBack("d");
    List<string> held = s.toList();
    s.pushFront("z");
    discard s.popBack();
    Output.printLine("{List.length(held)} {held == ["b", "c", "d"]} {s.toList() == ["z", "b", "c"]}");
    discard Debug.dump(s);
    Deque<string> e = new Deque(new List<string>());
    e.pushFront("x"); discard e.popFront();
    Output.printLine("{e == new Deque(new List<string>())} {e.isEmpty()} {e.popFront() ?? "none"} {e.popBack() ?? "none"}");

    PriorityQueue<string> q = new PriorityQueue(["seed"]);
    PriorityQueue<string> same = new PriorityQueue(["seed"]);
    q.insert("low", -5); q.insert("a", 9); q.insert("b", 9); q.insert("c", 3); q.insert("d", 9);
    same.insert("low", -5); same.insert("b", 9); same.insert("c", 3); same.insert("d", 9);
    Output.printLine("{q.peekMax() ?? "none"} {q.extractMax() ?? "none"} {q == same}");
    mutable string order = "";
    while (!q.isEmpty()) { order = order + (q.extractMax() ?? "?") + " "; }
    Output.printLine("{order}{q.size()} {q.extractMax() ?? "none"} {q.peekMax() ?? "none"} {same.size()}");
    PriorityQueue<int> big = new PriorityQueue(new List<int>());
    r = 1;
    for (int i in 0..2000) { r = mix(r); big.insert(i, r % 97 - 40); }
    mutable int sum = 0; mutable int k = 0;
    while (true) { int? v = big.extractMax(); if (var x = v) { k = k + 1; sum = (sum * 31 + x) % 1000003; } else { break; } }
    Output.printLine("{k} {sum}");
}
"#;

#[test]
fn a_deque_and_a_priority_queue_show_their_contents_only() {
    every_leg(
        "queues",
        "import Core.List; import Core.Deque; import Core.PriorityQueue; import Core.DebugModule; import Core.DebugModule.Debug;",
        QUEUES,
        concat!(
            "bad 0 size 3 empty pops true seed 3\n",
            "3 true true\n",
            "Deque { items: [\"z\", \"b\", \"c\"] }\n",
            "true true none none\n",
            "a a true\n",
            "b d c seed low 0 none none 5\n",
            "2000 257481\n",
        ),
    );
}

/// A subclass puts a `set` hook on the field the append stores to: the hook reads the old value, so the
/// place may not be emptied first.
#[test]
fn a_setter_that_reads_the_old_value_still_finds_it() {
    every_leg(
        "setter",
        "import Core.List;",
        r#"open class Box {
    public mutable List<int> items = [0, 1];
    public mutable string s = "ab";
    function add(int x): void { this.items = List.append(this.items, x); this.s = this.s + "{x}"; }
}
class Watched extends Box {
    public mutable string log = "";
    List<int> items {
        get => this.items;
        set(List<int> v) { if (List.length(v) > 2) { this.log = "{this.log}[{List.length(this.items)}>{List.length(v)}]"; } this.items = v; }
    }
    string s {
        get => this.s;
        set(string v) { if (v != "ab") { this.log = "{this.log}({this.s}>{v})"; } this.s = v; }
    }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    var w = new Watched();
    w.add(5);
    w.add(6);
    Output.printLine("{w.log} {List.length(w.items)} {w.s}");
}
"#,
        "[2>3](ab>ab5)[3>4](ab5>ab56) 4 ab56\n",
    );
}
