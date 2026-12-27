//! `self::m()`, `parent::m()` and `Base::m()` in a project: which class a name means depends on the namespace and
//! the `use`s of its file, and which method runs on the classes below, in whichever files they are.

use phorj::lift::project::{lift_directory, VendorMode};
use std::path::PathBuf;
use std::process::Command;

struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0); // left over at worst
    }
}

/// The report of the lift of these files with the draft of the class `App.A.Kid`, and what the lifted program prints when every file lifted.
fn lifted(tag: &str, files: &[(&str, &str)]) -> (String, Option<String>) {
    let name = format!("phorj_family_{tag}_{}", std::process::id());
    let tree = Tree(std::env::temp_dir().join(name));
    let _ = std::fs::remove_dir_all(&tree.0);
    let psr = r#"{"name":"a/b","autoload":{"psr-4":{"App\\":"src/"}}}"#;
    for (rel, text) in files.iter().chain(&[("composer.json", psr)]) {
        let at = tree.0.join("php").join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    let out = tree.0.join("out");
    lift_directory(&tree.0.join("php"), &out, VendorMode::Report).expect("the directory lifts");
    let read = |rel: &str| std::fs::read_to_string(out.join(rel)).unwrap_or_default();
    let mut report = read("LIFT-REPORT.md");
    let whole = format!("Lifted **{0} of {0}**", files.len());
    if !report.contains(&whole) {
        return (report, None);
    }
    report += &read("src/App/A/Kid.phg");
    let run = |flags: &[&str]| {
        let mut phg = Command::new(env!("CARGO_BIN_EXE_phg"));
        let ran = phg
            .arg("run")
            .args(flags)
            .arg(out.join("src/main.phg"))
            .output();
        let ran = ran.unwrap();
        assert!(ran.status.success(), "{tag}: {ran:?}");
        String::from_utf8(ran.stdout).unwrap()
    };
    let printed = run(&[]);
    assert_eq!(printed, run(&["--tree-walker"]), "{tag}");
    (report, Some(printed))
}

const BASE: &str =
    "<?php\nnamespace App;\nclass Base { public function m(): string { return \"base\"; } \
                    public function n(): string { return self::m(); } }\n";
const RUN: &str = "<?php\nuse App\\A\\Kid;\necho (new Kid())->n(), \"\\n\";\n";

/// PHP prints `base` for each: no call of phorj runs that method for a `Kid`, so the draft is refused.
#[test]
fn a_class_below_is_found_under_its_whole_name() {
    let direct = "<?php\nnamespace App\\A;\nuse App\\Base;\nclass Kid extends Base { public function m(): string { return \"kid\"; } }\n";
    let aliased = "<?php\nnamespace App\\A;\nuse App\\Base as AbstractBase;\nclass Kid extends abstractbase { public function m(): string { return \"kid\"; } }\n";
    let rooted = "<?php\nnamespace App\\A;\nclass Kid extends \\App\\Base { public function m(): string { return \"kid\"; } }\n";
    let other = "<?php\nnamespace App\\B;\nclass Kid { public function x(): string { return \"other\"; } }\n";
    for (tag, kid) in [("direct", direct), ("aliased", aliased), ("rooted", rooted)] {
        let files = [
            ("src/Base.php", BASE),
            ("src/A/Kid.php", kid),
            ("src/B/Kid.php", other),
            ("src/run.php", RUN),
        ];
        let (report, printed) = lifted(tag, &files);
        assert_eq!(printed, None, "{tag}: {report}");
        assert!(
            report.contains("`Base::m()` runs the method of `Base` whatever class"),
            "{tag}: {report}"
        );
    }
}

/// An unrelated class of the same short name takes nothing away, and the parent is called by the name its file
/// gives it.
#[test]
fn a_class_of_the_same_short_name_is_another_class() {
    let kid = "<?php\nnamespace App\\A;\nuse App\\Base as Root;\nclass Kid extends Root { \
               public function k(): string { return root::m() . parent::N() . self::own(); } \
               public function own(): string { return \"own\"; } }\n";
    let other = "<?php\nnamespace App\\B;\nclass Base { public function m(): string { return \"other\"; } }\n";
    let below = "<?php\nnamespace App\\B;\nclass Kid extends Base { public function m(): string { return \"below\"; } }\n";
    let run = "<?php\nuse App\\A\\Kid;\necho (new Kid())->k(), \"\\n\";\n";
    let files = [
        ("src/Base.php", BASE),
        ("src/A/Kid.php", kid),
        ("src/B/Base.php", other),
        ("src/B/Kid.php", below),
        ("src/run.php", run),
    ];
    let (report, printed) = lifted("same", &files);
    assert_eq!(printed.as_deref(), Some("basebaseown\n"), "{report}");
    assert!(report.contains("this.own()"), "{report}");
    assert!(!report.contains("// verify: `self::own()`"), "{report}");
}

/// `abs()` is a function of phorj's module `Math`, which a file cannot import beside a class `Math` of its
/// package, whichever file has that class.
#[test]
fn a_class_of_the_namespace_named_like_a_needed_module_is_refused() {
    let math = |ns: &str| {
        format!("<?php\nnamespace {ns};\nclass Math {{ public static function sq(int $x): int {{ return $x * $x; }} }}\n")
    };
    let kid = "<?php\nnamespace App\\A;\nclass Kid { public function n(): string { return (string) abs(-3); } }\n";
    let own = math("App\\A");
    let (report, printed) = lifted(
        "near",
        &[
            ("src/A/Math.php", &own),
            ("src/A/Kid.php", kid),
            ("src/run.php", RUN),
        ],
    );
    assert_eq!(printed, None, "{report}");
    assert!(
        report.contains("`Core.Math`") && report.contains("src/A/Kid.php"),
        "{report}"
    );
    let other = math("App");
    let (report, printed) = lifted(
        "far",
        &[
            ("src/Math.php", &other),
            ("src/A/Kid.php", kid),
            ("src/run.php", RUN),
        ],
    );
    assert_eq!(printed.as_deref(), Some("3\n"), "{report}");
}

/// One file has only its own types to look at.
#[test]
fn a_class_of_the_file_named_like_a_needed_module_is_refused() {
    let class = |name: &str| {
        format!("<?php\nclass {name} {{ public static function sq(int $x): int {{ return $x * $x; }} }}\necho abs({name}::sq(-3)), \"\\n\";\n")
    };
    let said = phorj::lift::lifter::lift_source(&class("Math")).unwrap_err();
    assert!(
        said.contains("`Core.Math`") && said.contains("type `Math`"),
        "{said}"
    );
    assert!(phorj::lift::lifter::lift_source(&class("Sums")).is_ok());
    // Its statements make the draft `package Main`, and the class is still in it.
    let spaced = class("Math").replace("<?php\n", "<?php\nnamespace App;\n");
    let said = phorj::lift::lifter::lift_source(&spaced).unwrap_err();
    assert!(said.contains("type `Math`"), "{said}");
}

/// The draft of the file with the statements is `package Main`: only the classes of no namespace are beside it.
#[test]
fn the_entry_has_the_classes_of_no_namespace_beside_it() {
    let output = |ns: &str| {
        format!("<?php\n{ns}class Output {{ public function n(): int {{ return 4; }} }}\n")
    };
    let kid =
        "<?php\nnamespace App\\A;\nclass Kid { public function n(): string { return \"kid\"; } }\n";
    let run = "<?php\nnamespace App;\nuse App\\A\\Kid;\necho (new Kid())->n(), \"\\n\";\n";
    let own = output("namespace App;\n");
    let (report, printed) = lifted(
        "entry",
        &[
            ("src/Output.php", &own),
            ("src/A/Kid.php", kid),
            ("src/run.php", run),
        ],
    );
    assert_eq!(printed.as_deref(), Some("kid\n"), "{report}");
    let none = output("");
    let (report, printed) = lifted(
        "bare",
        &[
            ("src/Output.php", &none),
            ("src/A/Kid.php", kid),
            ("src/run.php", run),
        ],
    );
    assert_eq!(printed, None, "{report}");
    assert!(report.contains("`Core.Output`"), "{report}");
}
