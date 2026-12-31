//! What the VM does in one step instead of op by op gives the same result, the same fault and the same trace. The
//! expected texts are those of the engine that did it op by op.

mod legs;

use legs::{every_leg, BIN};
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures(dir: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    root.join("tests/fixtures/vm_steps").join(dir)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The output of a program of `tests/fixtures/vm_steps`.
fn same_as_before(name: &str) {
    let of = |end: &str| read(&fixtures("").join(format!("{name}.{end}")));
    assert_eq!(every_leg(&format!("steps-{name}"), &of("phg")), of("out"));
}

/// Small functions that only look: `match` over an enum of the program and over `Json`, lookups, fields, callbacks.
#[test]
fn functions_that_only_look() {
    same_as_before("looks");
}

/// Maps whose keys the program names.
#[test]
fn maps_with_named_keys() {
    same_as_before("records");
}

/// Loops, also over a list that changes meanwhile.
#[test]
fn loops_and_counters() {
    same_as_before("loops");
}

#[test]
fn comparators() {
    same_as_before("sorts");
}

/// The search, the trimming and the list search of the native code.
#[test]
fn searching_and_trimming() {
    same_as_before("texts");
}

/// A line that the program keeps stays what it was when the next ones are read.
#[test]
fn lines_of_a_file() {
    same_as_before("lines");
}

/// The bags of a request, before and after their maps are made.
#[test]
fn the_parts_of_a_request() {
    same_as_before("request");
}

/// The objects of one request serve the next one, but never while the program still has them.
#[test]
fn what_is_kept_of_a_request() {
    same_as_before("kept");
}

/// How many characters, elements or entries, of a local and of what a call gives; lists that grow.
#[test]
fn sizes_and_growing_lists() {
    same_as_before("sizes");
}

/// A program that no test here names would never run.
#[test]
fn every_program_of_the_folder_has_a_test() {
    let me = include_str!("vm_steps.rs");
    let mut programs = 0;
    for file in std::fs::read_dir(fixtures("")).unwrap() {
        let file = file.unwrap().path();
        if file.extension().is_some_and(|e| e == "phg") {
            let name = file.file_stem().unwrap().to_str().unwrap();
            let named = [format!("(\"{name}\")"), format!("(\"{name}.phg\")")];
            assert!(named.iter().any(|n| me.contains(n)), "{name}");
            programs += 1;
        }
    }
    assert_eq!(programs, 11);
}

/// Bags of a request that the program makes itself.
#[test]
fn bags_of_the_program() {
    same_as_before("bags");
}

/// The output and the exit code of a program whose `main` is `body`, the same on the three native legs.
fn natively(name: &str, head: &str, body: &str) -> (String, Option<i32>) {
    let [vm, no_jit, tree] = on_each_leg(name, head, body);
    assert_eq!(no_jit, vm, "--no-jit");
    assert_eq!(tree, vm, "--tree-walker");
    vm
}

/// The first two lines and the exit code on the VM, without native code and on the tree-walker, which names other lines
/// in a trace and the column of a fault.
fn on_each_leg(name: &str, head: &str, body: &str) -> [(String, Option<i32>); 3] {
    let entry = "import Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n";
    let main = format!("#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{body}\n}}\n");
    of_each_leg(name, &format!("package Main;\n{entry}{head}\n{main}"))
}

fn of_each_leg(name: &str, program: &str) -> [(String, Option<i32>); 3] {
    let file = std::env::temp_dir().join(format!("phorj-steps-{name}-{}.phg", std::process::id()));
    std::fs::write(&file, program).unwrap();
    let legs = [None, Some("--no-jit"), Some("--tree-walker")].map(|leg| {
        let mut run = Command::new(BIN);
        let done = run.arg("run").args(leg).arg(&file).output().unwrap();
        let text = [done.stdout, done.stderr].concat();
        (
            String::from_utf8_lossy(&text).into_owned(),
            done.status.code(),
        )
    });
    let _ = std::fs::remove_file(&file);
    legs.map(|(text, code)| {
        let text: Vec<&str> = text.lines().take(2).collect();
        (text.join("\n"), code)
    })
}

/// `Test.assertFaults` takes a fault for its answer, and nothing of the closure is left behind, however deep in it and
/// in the callbacks of a native it happened. (`phg test` runs on the tree-walker, so it cannot tell.)
#[test]
fn a_fault_that_is_an_answer() {
    let src = r#"package Main;
import Core.List;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Test;

function low(int x): int { return 6 / x; }
function deep(int x): int { return low(x) + 1; }
function caught(int x): int { try { return deep(x) + low(x); } finally { discard low(1); } }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int a = 7;
    int z = 0;
    Test.assertFaults(function(): int => List.length(List.map([1, z], function(int x) => low(x))));
    Test.assertFaults(function(): int => 1 + deep(z) * 2);
    Test.assertFaults(function(): int => 1 + caught(z));
    Output.printLine("{a + z}");
}
"#;
    assert_eq!(every_leg("steps-answer", src), "7\n");
}

/// A fault that runs a `finally` stays the fault of the program when that `finally` is content with another one. One
/// that nobody takes there replaces it.
#[test]
fn a_fault_on_its_way_out_keeps_its_place() {
    let head = "import Core.List;\n\
                function low(int x): int { return 6 / x; }\n\
                function caught(int x): int { try { return low(x); } finally { discard low(1); } }";
    let run = |name: &str, head: &str, inside: &str| {
        let body = format!(
            "int z = 0;\nList<int> xs = [1];\n\
             try {{ discard xs[9]; }} finally {{ {inside} Output.printLine(\"cleaned\"); }}"
        );
        natively(name, head, &body)
    };
    let taken = "Test.assertFaults(function(): int => caught(z));";
    let (text, code) = run("taken", &format!("import Core.Test;\n{head}"), taken);
    assert!(text.starts_with("cleaned\n"), "{text}");
    assert!(text.contains("list index out of range"), "{text}");
    assert_eq!(code, Some(1));
    let fresh = "discard List.map([1, z], function(int x) => caught(x));";
    let (text, code) = run("fresh", head, fresh);
    assert!(text.contains("division by zero"), "{text}");
    assert_eq!(code, Some(1));
}

/// A fault inside that `finally` which an error replaces is over once the error is caught.
#[test]
fn a_fault_that_an_error_replaced_is_over() {
    let head = "import Core.List;\n\
                class LowError implements Error { constructor(public string message) {} }\n\
                function bad(int z): int throws LowError {\n\
                try { return 6 / z; } finally { if (z == 0) { throw new LowError(\"low\"); } }\n}";
    let body = "int z = 0;\nList<int> xs = [1];\n\
                try { discard xs[9]; }\n\
                finally { try { discard bad(z); } catch (LowError e) { Output.printLine(e.message); } }";
    let (text, code) = natively("replaced", head, body);
    assert!(text.starts_with("low\n"), "{text}");
    assert!(text.contains("list index out of range"), "{text}");
    assert_eq!(code, Some(1));
}

/// `#[UncheckedOverflow]` holds for the lambdas written in the function, wherever they are called, and for no other.
#[test]
fn a_lambda_wraps_where_it_is_written() {
    let head = "import Core.List;\nimport Core.Test;\nimport Core.Runtime.Integer.UncheckedOverflow;\n\
                #[UncheckedOverflow]\nfunction inside(List<int> xs): int {\n\
                return List.map(xs, function(int x) => x * 9223372036854775807)[0]; }\n\
                #[UncheckedOverflow]\nfunction made(): (int) -> int { return function(int x) => x * 9223372036854775807; }\n\
                #[UncheckedOverflow]\nfunction calls((int) -> int f): int { return f(2); }\n\
                #[UncheckedOverflow]\nfunction twice(): int {\n\
                () -> int g = function(): int { (int) -> int h = function(int x) => x * 9223372036854775807; return h(2); };\n\
                return g(); }";
    let body = "(int) -> int f = made();\nOutput.printLine(\"{inside([2])} {f(2)} {twice()}\");\n\
                Test.assertFaults(function(): int => calls(function(int x) => x * 9223372036854775807));";
    assert_eq!(
        natively("lexical", head, body),
        ("-2 -2 -2".into(), Some(0))
    );
}

/// What a class has is not written in the function that makes an object, reads a property or starts the program.
#[test]
fn an_initializer_does_not_wrap_for_who_runs_it() {
    let head = "import Core.Test;\nimport Core.Runtime.Integer.UncheckedOverflow;\n\
                function most(): int { return 9223372036854775807; }\n\
                class Kept { static (int) -> int all = function(int x) => x * 9223372036854775807; static int n = most();\n\
                public (int) -> int one = function(int x) => x * 9223372036854775807;\n\
                constructor(public mutable int a) {}\n\
                int twice { get => this.a * 2; set(int v) { this.a = v * 2; } } }\n\
                class Early { public int n = most() * 2; }\n\
                #[UncheckedOverflow]\nfunction made(): Kept { return new Kept(most()); }\n\
                #[UncheckedOverflow]\nfunction reads(Kept k): int { return k.twice; }\n\
                #[UncheckedOverflow]\nfunction writes(Kept k): int { k.twice = most(); return 1; }\n\
                #[UncheckedOverflow]\nfunction makes(): int { return (new Early()).n; }\n\
                #[UncheckedOverflow]";
    let checks = "Kept k = made();\n(int) -> int all = Kept.all;\n(int) -> int one = k.one;\n\
                  Test.assertFaults(function(): int => all(2));\nTest.assertFaults(function(): int => one(2));\n\
                  Test.assertFaults(function(): int => reads(k));\nTest.assertFaults(function(): int => writes(k));\n\
                  Test.assertFaults(function(): int => makes());\n\
                  (int) -> int here = function(int x) => x * 9223372036854775807;\n";
    let alone = format!("{checks}Output.printLine(\"{{here(2)}} {{Kept.n * 2}}\");");
    let said = natively("initializers", head, &alone);
    assert_eq!(said, ("-2 -2".into(), Some(0)));
    // The same with tasks, which another loop runs.
    let tasks = format!(
        "{checks}Task<int> t = spawn makes2();\nOutput.printLine(\"{{here(2)}} {{Kept.n * 2}} {{t.join()}}\");"
    );
    let two = "#[UncheckedOverflow]\nfunction makes2(): int { return most() * 2; }\n";
    let head = head.replacen("class Early", &format!("{two}class Early"), 1);
    let said = natively("initializers-tasks", &head, &tasks);
    assert_eq!(said, ("-2 -2 -2".into(), Some(0)));
    let head = "import Core.Runtime.Integer.UncheckedOverflow;\nfunction most(): int { return 9223372036854775807; }\n\
                class Bad { static int n = most() * 2; }\n#[UncheckedOverflow]";
    for (text, code) in on_each_leg("initializer", head, "Output.printLine(\"{Bad.n}\");") {
        assert!(text.contains("integer overflow\nclass Bad"), "{text}");
        assert_eq!(code, Some(1));
    }
}

/// The function that starts the program is a declaration. Others may have its name, before it or after it, and one of
/// them may wrap while the other does not: the computed statics are set once, and the right one runs.
#[test]
fn an_entry_that_shares_its_name() {
    let head = "import Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                import Core.Runtime.Integer.UncheckedOverflow;\n\
                function seven(): int { Output.printLine(\"init\"); return 7; }\n\
                class Kept { static int n = seven(); }\n";
    let entry = "#[Entry(kind: EntryKind.Cli)] U\nfunction start(): void { Output.printLine(\"{Kept.n}\"); }\n";
    let other = "V\nfunction start(int x): void { Output.printLine(\"other\"); }\n";
    let wraps = "#[UncheckedOverflow]";
    for (u, v) in [(wraps, ""), ("", wraps), (wraps, wraps)] {
        let (entry, other) = (entry.replace('U', u), other.replace('V', v));
        for both in [format!("{entry}{other}"), format!("{other}{entry}")] {
            for said in of_each_leg("shared-name", &format!("package Main;\n{head}{both}")) {
                assert_eq!(said, ("init\n7".into(), Some(0)), "{both}");
            }
        }
    }
}

/// `#[UncheckedOverflow]` is for free functions. On a method that starts the program it changes nothing, with tasks or
/// without them, and the computed statics are set once.
#[test]
fn an_entry_that_is_a_method_does_not_wrap() {
    let head = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                import Core.Runtime.Integer.UncheckedOverflow;\n\
                function most(): int { Output.printLine(\"init\"); return 9223372036854775807; }\n\
                class Kept { static int n = most(); }\nfunction one(): int { return 1; }\n\
                class App {\n#[Entry(kind: EntryKind.Cli)] #[UncheckedOverflow]\nstatic function main(): void {\n";
    let bodies = [
        "Output.printLine(\"{Kept.n + 1}\");",
        "Task<int> t = spawn one();\nOutput.printLine(\"{Kept.n + t.join()}\");",
    ];
    for body in bodies {
        for (text, code) in of_each_leg("method-entry", &format!("{head}{body}\n}}\n}}\n")) {
            let (first, then) = text.split_once('\n').unwrap();
            assert!(
                first == "init" && then.contains("integer overflow"),
                "{text}"
            );
            assert_eq!(code, Some(1));
        }
    }
}

/// A program may call the function that starts it: the computed statics are set once, before it, and keep what it wrote.
#[test]
fn an_entry_that_is_called_again() {
    let head = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                import Core.Runtime.Integer.UncheckedOverflow;\n\
                function zero(): int { return 0; }\nfunction one(): int { return 1; }\n\
                class K { static mutable int c = zero(); }\n";
    let body = "K.c = K.c + 1;\nif (K.c < 3) { AGAIN; }\nif (K.c == 3) { K.c = 9; Output.printLine(\"{K.c}\"); }\n";
    for wraps in ["", " #[UncheckedOverflow]"] {
        let entry = format!("#[Entry(kind: EntryKind.Cli)]{wraps}\n");
        let head = match wraps {
            "" => head.replace("import Core.Runtime.Integer.UncheckedOverflow;\n", ""),
            _ => head.to_string(),
        };
        let free =
            format!("{head}{entry}function main(): void {{\n{body}}}\n").replace("AGAIN", "main()");
        let method =
            format!("{head}class App {{\n{entry}static function main(): void {{\n{body}}}\n}}\n");
        let method = method.replace("AGAIN", "App.main()");
        for program in [free, method] {
            let tasks = "Task<int> t = spawn one();\nK.c = K.c + t.join();";
            for program in [program.clone(), program.replace("K.c = K.c + 1;", tasks)] {
                for said in of_each_leg("called-again", &program) {
                    assert_eq!(said, ("9".into(), Some(0)), "{program}");
                }
            }
        }
    }
}

/// A name without a value has no first one.
#[test]
fn a_bag_with_a_name_without_a_value() {
    for ask in ["get(\"a\") ?? \"-\"", "getOrDefault(\"a\", \"-\")"] {
        for bag in ["ParamBag", "HeaderBag"] {
            let body = format!(
                "{bag} b = new {bag}([\"a\" => new List<string>()]);\nOutput.printLine(b.{ask});"
            );
            let (text, code) = natively("empty", &format!("import Core.Http.{bag};"), &body);
            assert!(text.contains(": list index out of range\n"), "{text}");
            assert_eq!(code, Some(1));
        }
    }
}

/// Program code can call the natives behind the library. A class of its own that has the name of a bag ends in a fault,
/// and no value of another type comes back.
#[test]
fn natives_of_the_library_with_other_objects() {
    let bags = [
        ("class ParamBag {}", "new ParamBag()"),
        (
            "class ParamBag { constructor(public int data) {} }",
            "new ParamBag(1)",
        ),
        (
            "class ParamBag { constructor(public Map<string, int> data) {} }",
            "new ParamBag([\"a\" => 1])",
        ),
        (
            "class ParamBag { constructor(public Map<string, List<int>> data) {} }",
            "new ParamBag([\"a\" => [1]])",
        ),
    ];
    for (class, bag) in bags {
        let head = format!("import Core.Native.Http as Raw;\n{class}");
        let body = format!("Output.printLine(Raw.paramFirst({bag}, \"a\") ?? \"-\");");
        let (text, code) = natively("others", &head, &body);
        assert!(
            text.contains(": a bag holds a (Map<string, List<string>>)\n"),
            "{text}"
        );
        assert_eq!(code, Some(1));
    }
    let head = "import Core.List;\nimport Core.Native.FileSystem as Raw;";
    let body = "List<string> old = [\"stale\"];\nList<string> got = Raw.splitLines(old, \"\");\n\
                Output.printLine(\"{List.length(got)} {old[0]}\");";
    let got = natively("split", head, body);
    assert_eq!(got, ("0 stale".into(), Some(0)));
}

/// All values of a name are the list the bag holds, not a copy for each question: whoever sends a request picks how many
/// there are.
#[test]
fn all_values_of_a_name_are_not_copied() {
    let body = "mutable List<string> many = new List<string>();\n\
                for (int i in 0..20000) { many = List.append(many, \"v\"); }\n\
                ParamBag b = new ParamBag([\"a\" => many]);\n\
                mutable int n = 0;\n\
                for (int i in 0..20000) { n += String.length(b.getAll(\"a\")[i]); }\n\
                Output.printLine(\"{n}\");";
    let start = std::time::Instant::now();
    let head = "import Core.List;\nimport Core.String;\nimport Core.Http.ParamBag;";
    let got = natively("all", head, body);
    assert_eq!(got, ("20000".into(), Some(0)));
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// A number in the place of a text is a fault where it is used, also in native code.
#[test]
fn a_list_of_a_bag_of_the_program() {
    let head = "import Core.String;\nimport Core.Native.Http as Raw;\n\
                class ParamBag { constructor(public Map<string, List<int | string>> data) {} }\n\
                function all(List<string> xs): int {\n\
                  mutable int n = 0;\n\
                  for (int i in 0..1000) { n += String.length(xs[i % 2]); }\n\
                  return n;\n}";
    let body =
        "Output.printLine(\"{all(Raw.paramAll(new ParamBag([\"a\" => [\"x\", 2]]), \"a\"))}\");";
    let (text, code) = natively("raw-all", head, body);
    assert_eq!(code, Some(1), "{text}");
}

/// A text that is no key but what the next op takes, behind something that looks like the beginning of a map.
#[test]
fn texts_that_are_no_keys() {
    let head = "import Core.String;";
    let body = "int x = 1;\nstring a = \"k\";\nint b = x;\ndiscard String.length(\"abc\");\n\
                Output.printLine(\"{a}{b}\");";
    assert_eq!(natively("keys", head, body), ("k1".into(), Some(0)));
}

/// What the steps cost to prepare grows with the length of the code, not with its square. 200,000 locals in a list took
/// minutes; so did other code in which many places look like the beginning of a step. Eight times the code may take 24
/// times as long, not 64: a limit in seconds would only tell how busy the machine is.
#[test]
fn long_code() {
    let took = |n: usize, ty: &str, what: &str| {
        let list = format!("[{}x]", format!("{what}, ").repeat(n));
        let many = list.matches(',').count() + 1;
        let print = "Output.printLine(\"{List.length(xs)}\");";
        let body = format!("int x = 1;\nList<{ty}> xs = {list};\n{print}");
        let start = std::time::Instant::now();
        let done = natively("long", "import Core.List;", &body);
        assert_eq!(done, (many.to_string(), Some(0)));
        start.elapsed()
    };
    let (int, both) = ("int", "int | string");
    for (ty, what) in [
        (int, "x"),
        (int, "7"),
        (both, "\"a\", x, x, x, x"),
        (both, "\"a\""),
    ] {
        let grows = || took(100_000, ty, what).as_secs_f64() / took(12_500, ty, what).as_secs_f64();
        let least = (0..3).map(|_| grows()).find(|g| *g < 24.0);
        assert!(least.is_some(), "{what}");
    }
}

/// Numbers of every length as text.
#[test]
fn numbers_as_text() {
    let out = every_leg("steps-digits", &read(&fixtures("digits.phg")));
    assert!(out.lines().count() > 20_000, "{}", out.lines().count());
}

/// A line that repeats itself, once: the trace of an endless recursion has thousands of them.
fn once(text: &str) -> String {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    lines.dedup();
    lines.concat()
}

/// The message, the trace and the exit code of programs that end in a fault. In a `.tree` the tree-walker names the
/// line where the statement begins, as it always did.
#[test]
fn faults_keep_their_message_and_their_place() {
    let mut seen = 0;
    for file in std::fs::read_dir(fixtures("faults")).unwrap() {
        let file = file.unwrap().path();
        if file.extension().is_none_or(|e| e != "phg") {
            continue;
        }
        let want = read(&file.with_extension("out"));
        assert!(want.starts_with("start\n"), "{}", file.display());
        let tree = file.with_extension("tree");
        let of_tree = if tree.exists() {
            read(&tree)
        } else {
            want.clone()
        };
        for (leg, want) in [
            ("", &want),
            ("--no-jit", &want),
            ("--tree-walker", &of_tree),
        ] {
            let leg = Some(leg).filter(|l| !l.is_empty());
            let name = file.file_name().unwrap();
            // Beside the file, for a message names the path it was given.
            let done = Command::new(BIN)
                .current_dir(fixtures("faults"))
                .arg("run")
                .args(leg)
                .arg(name)
                .output()
                .unwrap();
            let got = [done.stdout, done.stderr].concat();
            let got = once(&String::from_utf8_lossy(&got));
            assert_eq!(&got, want, "{name:?} {leg:?}");
            assert_eq!(done.status.code(), Some(1), "{name:?} {leg:?}");
        }
        seen += 1;
    }
    assert_eq!(seen, 25);
}

/// The length of one local right behind other locals that lie before it.
#[test]
fn a_length_behind_other_locals() {
    let src = r#"package Main;
import Core.List;
import Core.Map;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.String;

class Pad {
    constructor(private string by) {}
    public function to(string s, int n): string {
        return "{this.by}{s}{n}";
    }
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string a = "aa";
    string b = "bbb";
    string c = "c";
    List<int> xs = [4, 5, 6, 7];
    Map<string, int> m = ["k" => 1];
    Pad p = new Pad("<");
    Output.printLine("{a}{b}{String.length(c)}");
    Output.printLine("{a}{String.length(b)}{b}{String.length(c)}");
    Output.printLine("{c}{List.length(xs)}");
    Output.printLine(p.to(b, String.length(c)));
    Output.printLine("{List.length(xs)}{Map.size(m)}");
}
"#;
    assert_eq!(
        every_leg("steps-lengths", src),
        "aabbb1\naa3bbb1\nc4\n<bbb1\n41\n"
    );
}
