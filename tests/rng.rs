//! DEC-656 — `Random.Rng`, a seeded generator the caller owns, pinned on every leg (VM, `--no-jit`,
//! tree-walker, transpiled PHP). An instance seeded with `s` draws exactly the stream the global
//! `Random.seed(s)` draws (same xorshift64, same seed mix, same three `intBetween` spans), and drawing
//! from it never moves the global stream.
//!
//! The differential only checks that the legs agree, so each line of [`STREAM_SRC`] prints the
//! instance's draw beside the global's: the test asserts the two columns are equal on every line, then
//! pins the whole text. The expected text was produced by the GLOBAL generator alone (both columns are
//! the global's draw), before `Rng` existed, on the VM, the tree-walker and PHP 8.6 (2026-12-10).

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
        eprintln!("SKIP rng php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        return None;
    }
    Some(cand)
}

/// One leg's outcome: its name, whether it exited 0, its stdout and its stderr.
struct Leg {
    name: &'static str,
    ok: bool,
    out: String,
    err: String,
}

fn run(name: &'static str, argv: &[&str]) -> Leg {
    let o = Command::new(argv[0]).args(&argv[1..]).output().unwrap();
    Leg {
        name,
        ok: o.status.success(),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// Every leg of `src`: the three native ones, then PHP when an oracle is present.
fn legs(tag: &str, src: &str) -> Vec<Leg> {
    let dir = std::env::temp_dir().join(format!("phorj-rng-{tag}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    fs::write(&file, src).unwrap();
    let f = file.to_str().unwrap();
    let mut all = vec![
        run("vm", &[BIN, "run", f]),
        run("no-jit", &[BIN, "run", "--no-jit", f]),
        run("tree-walker", &[BIN, "run", "--tree-walker", f]),
    ];
    let code = phorj::cli::cmd_transpile(src).expect("transpiles");
    if let Some(php) = php_bin() {
        let php_file = dir.join("prog.php");
        fs::write(&php_file, code).unwrap();
        all.push(run("php", &[&php, "-n", php_file.to_str().unwrap()]));
    }
    let _ = fs::remove_dir_all(&dir);
    all
}

const STREAM_SRC: &str = r#"package Main;
import Core.Output;
import Core.Random;
import Core.Random.Rng;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    for (int seed in [0, 1, 42, -7046029254386353131, -1]) {
        Rng r = new Rng(seed);
        Random.seed(seed);
        Output.printLine("{seed} int {r.nextInt()} {Random.nextInt()}");
        Output.printLine("{seed} float {r.nextFloat()} {Random.nextFloat()}");
        Output.printLine("{seed} small {r.intBetween(-5, 5)} {Random.intBetween(-5, 5)}");
        Output.printLine("{seed} wide {r.intBetween(-1, 9223372036854775806)} {Random.intBetween(-1, 9223372036854775806)}");
        Output.printLine("{seed} full {r.intBetween(-9223372036854775807 - 1, 9223372036854775807)} {Random.intBetween(-9223372036854775807 - 1, 9223372036854775807)}");
        Output.printLine("{seed} one {r.intBetween(7, 7)} {Random.intBetween(7, 7)}");
    }
}
"#;

/// Seed 0 and the mix constant itself land on the same state (the native maps a zero state to the
/// constant), so their lines match; the `wide` and `full` spans reach the native's second and third
/// `intBetween` branches.
const STREAM_EXPECTED: &str = concat!(
    "0 int 6637030065269067181 6637030065269067181\n",
    "0 float 0.7886026767126735 0.7886026767126735\n",
    "0 small -2 -2\n",
    "0 wide 3485510186621062259 3485510186621062259\n",
    "0 full 3236705911238380268 3236705911238380268\n",
    "0 one 7 7\n",
    "1 int 6637030066334297580 6637030066334297580\n",
    "1 float 0.913595169343235 0.913595169343235\n",
    "1 small 1 1\n",
    "1 wide 4975334162250615888 4975334162250615888\n",
    "1 full -6131922127607244663 -6131922127607244663\n",
    "1 one 7 7\n",
    "42 int 6637030024780318471 6637030024780318471\n",
    "42 float 0.5388875328834244 0.5388875328834244\n",
    "42 small 5 5\n",
    "42 wide 1757685826869934363 1757685826869934363\n",
    "42 full 7096064440829827694 7096064440829827694\n",
    "42 one 7 7\n",
    "-7046029254386353131 int 6637030065269067181 6637030065269067181\n",
    "-7046029254386353131 float 0.7886026767126735 0.7886026767126735\n",
    "-7046029254386353131 small -2 -2\n",
    "-7046029254386353131 wide 3485510186621062259 3485510186621062259\n",
    "-7046029254386353131 full 3236705911238380268 3236705911238380268\n",
    "-7046029254386353131 one 7 7\n",
    "-1 int 6637030065948545645 6637030065948545645\n",
    "-1 float 0.8364049526891261 0.8364049526891261\n",
    "-1 small -5 -5\n",
    "-1 wide 164558836604421006 164558836604421006\n",
    "-1 full 3601549365832100552 3601549365832100552\n",
    "-1 one 7 7\n",
);

#[test]
fn an_rng_draws_the_global_stream_of_its_seed_on_every_leg() {
    for leg in legs("stream", STREAM_SRC) {
        assert!(leg.ok, "{}: {}", leg.name, leg.err);
        for line in leg.out.lines() {
            let cols: Vec<&str> = line.split(' ').collect();
            assert_eq!(cols.len(), 4, "{}: {line}", leg.name);
            assert_eq!(
                cols[2], cols[3],
                "{}: instance and global differ: {line}",
                leg.name
            );
        }
        assert_eq!(leg.out, STREAM_EXPECTED, "{}", leg.name);
    }
}

/// Two instances with one seed draw the same stream however their draws interleave, and neither
/// constructing nor drawing from an instance moves the global stream.
#[test]
fn instances_are_independent_of_each_other_and_of_the_global() {
    let src = r#"package Main;
import Core.Output;
import Core.Random;
import Core.Random.Rng;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Random.seed(5);
    int first = Random.nextInt();
    int second = Random.nextInt();
    Random.seed(5);
    int a = Random.nextInt();
    Rng x = new Rng(9);
    Rng y = new Rng(9);
    int x1 = x.nextInt();
    int x2 = x.nextInt();
    int y1 = y.nextInt();
    int b = Random.nextInt();
    int y2 = y.nextInt();
    Output.printLine("{first == a} {second == b} {x1 == y1} {x2 == y2} {x1 != x2}");
}
"#;
    for leg in legs("independent", src) {
        assert!(leg.ok, "{}: {}", leg.name, leg.err);
        assert_eq!(leg.out, "true true true true true\n", "{}", leg.name);
    }
}

/// `intBetween` with `hi < lo` faults on every leg, as the global's does, naming the method.
#[test]
fn int_between_with_hi_below_lo_faults_on_every_leg() {
    let src = r#"package Main;
import Core.Output;
import Core.Random.Rng;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Rng r = new Rng(1);
    Output.printLine("before");
    Output.printLine("{r.intBetween(3, 2)}");
}
"#;
    for leg in legs("fault", src) {
        assert!(!leg.ok, "{}: exited 0: {}", leg.name, leg.out);
        // PHP prints its uncaught-exception report on stdout (`php -n` displays errors), after the line.
        assert!(leg.out.starts_with("before\n"), "{}: {}", leg.name, leg.out);
        let text = format!("{}{}", leg.out, leg.err);
        assert!(
            text.contains("Rng.intBetween: hi must be >= lo"),
            "{}: {text}",
            leg.name
        );
    }
}

/// `phg check` on a program whose imports and body are given; returns (success, all output).
fn check(imports: &str, body: &str, tag: &str) -> (bool, String) {
    let src = format!(
        "package Main;\nimport Core.Output;\n{imports}import Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{body}}}\n"
    );
    let dir = std::env::temp_dir().join(format!("phorj-rng-gate-{tag}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    fs::write(&file, src).unwrap();
    let o = Command::new(BIN)
        .args(["check", file.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    (o.status.success(), text)
}

/// `Rng` is reached only through an import, like every injected type ("nothing in the wind"): the
/// member import or the module qualifier names it, bare it is refused, with no import it is unknown,
/// and the member import alone does not bring in the module's natives.
#[test]
fn rng_is_reached_only_through_its_import() {
    let draw = "    Rng r = new Rng(1);\n    Output.printLine(\"{r.nextInt()}\");\n";

    let (ok, err) = check("", draw, "none");
    assert!(!ok, "{err}");

    let (ok, err) = check("import Core.Random;\n", draw, "bare");
    assert!(!ok && err.contains("E-INJECTED-TYPE-BARE"), "{err}");

    let (ok, err) = check("import Core.Random.Rng;\n", draw, "member");
    assert!(ok, "{err}");

    let qualified = "    var r = new Random.Rng(1);\n    Output.printLine(\"{r.nextInt()} {Random.nextInt()}\");\n";
    let (ok, err) = check("import Core.Random;\n", qualified, "qualified");
    assert!(ok, "{err}");

    let (ok, err) = check(
        "import Core.Random;\nimport Core.Random.Nope;\n",
        "    Nope n = new Nope();\n    Output.printLine(\"{Random.nextInt()}\");\n",
        "unknown",
    );
    // A non-enum Core module refuses an unknown member import as an unknown type at its use (and as
    // an unused import when nothing names it), like `Core.Process.Nope`; only `Core.Json`, whose module
    // is also an enum, reports `E-IMPORT-UNKNOWN`.
    assert!(!ok && err.contains("unknown type `Nope`"), "{err}");

    let (ok, err) = check(
        "import Core.Random.Rng;\n",
        "    Rng r = new Rng(1);\n    Output.printLine(\"{Random.nextInt()}\");\n",
        "member-only",
    );
    assert!(!ok && err.contains("Random"), "{err}");
}

/// The generator's state and its step are private: user code reads neither.
#[test]
fn rng_state_and_step_are_private() {
    for (tag, expr, code) in [
        ("state", "r.state", "E-FIELD-VISIBILITY"),
        ("step", "r.step()", "E-METHOD-VISIBILITY"),
    ] {
        let body = format!("    Rng r = new Rng(1);\n    Output.printLine(\"{{{expr}}}\");\n");
        let (ok, err) = check("import Core.Random.Rng;\n", &body, tag);
        assert!(!ok && err.contains(code), "{tag}: {err}");
    }
}

/// A program that declares its own `Rng` class beside `import Core.Random;` keeps compiling and
/// keeps its own class (a user declaration replaces the injected one of the same kind).
#[test]
fn a_user_class_named_rng_still_wins() {
    let src = r#"package Main;
import Core.Output;
import Core.Random;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
class Rng {
    constructor(public int n) {}
    function nextInt(): int { return this.n; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Random.seed(1);
    Rng r = new Rng(4);
    Output.printLine("{r.nextInt()} {Random.intBetween(9, 9)}");
}
"#;
    for leg in legs("user-class", src) {
        assert!(leg.ok, "{}: {}", leg.name, leg.err);
        assert_eq!(leg.out, "4 9\n", "{}", leg.name);
    }
}

/// A user type of ANOTHER kind named `Rng` (enum, interface, trait) beside `import Core.Random;`
/// collides with the injected class (`E-DUP-TYPE`), as a user enum named `JsonOptions` beside
/// `import Core.Json;` already did: only a same-kind declaration replaces an injected type. Whether
/// every clash should replace or be refused is PENDING as DEC-686; replacing a type other prelude
/// code names breaks that code, so the clash stays a clear refusal until the ruling.
#[test]
fn a_user_type_of_another_kind_named_rng_collides_with_it() {
    let cases = [
        ("enum", "enum Rng { A(), B() }\n", "    Rng v = new Rng.B();\n"),
        (
            "interface",
            "interface Rng { function n(): int; }\nclass K implements Rng { function n(): int { return 2; } }\n",
            "    Rng k = new K();\n",
        ),
        (
            "trait",
            "trait Rng { function n(): int { return 2; } }\nclass K { use Rng; }\n",
            "    Output.printLine(\"{new K().n()}\");\n",
        ),
    ];
    for (tag, decl, body) in cases {
        // The body uses both imports, so only the clash can refuse the program.
        let body = format!("{body}    Output.printLine(\"{{Random.intBetween(9, 9)}}\");\n");
        let (ok, text) = check(&format!("import Core.Random;\n{decl}"), &body, tag);
        assert!(
            !ok,
            "{tag}: a clash with the injected `Rng` must be refused"
        );
        assert!(
            text.contains("E-DUP-TYPE") && text.contains("Rng"),
            "{tag}: {text}"
        );
    }
}
