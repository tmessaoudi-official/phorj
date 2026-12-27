//! One name for a module and for a type of the file.

use super::{agrees, entry, refused};

/// `Math.abs(x)` would name the module's function and the class's method.
#[test]
fn a_module_import_may_not_take_the_name_of_a_type_of_the_file() {
    let lib = [
        ("Acme/Lib/Math.phg", "package Acme.Lib;\npublic class Math { public static function abs(int x): int { return 42; } }"),
        ("Acme/Shop/total.phg", "package Acme.Shop;\nfunction total(): int { return 1; }"),
    ];
    let abs = "public static function abs(int x): int { return 42; }";
    for (imports, decls, body) in [
        (
            "import Core.Math;",
            format!("class Math {{ {abs} }}"),
            "Math.abs(-1)",
        ),
        (
            "import Core.Math as Zed;",
            format!("class Zed {{ {abs} }}"),
            "Zed.abs(-1)",
        ),
        (
            "import Core.Math;",
            format!("trait Math {{ {abs} }}"),
            "Math.abs(-1)",
        ),
        (
            "import Core.Math;",
            "enum Math { One }".into(),
            "Math.abs(-1)",
        ),
        (
            "import Core.Math;",
            "interface Math {}".into(),
            "Math.abs(-1)",
        ),
        (
            "import Core.Math;",
            "type Math = int;".into(),
            "Math.abs(-1)",
        ),
        (
            "import Core.Math; import Acme.Lib.Math;",
            String::new(),
            "Math.abs(-1)",
        ),
        (
            "import Core.Math as Money; import Acme.Lib.Math as Money;",
            String::new(),
            "Money.abs(-1)",
        ),
        (
            "import Core.Abort;",
            "class Abort { public static function panic(string s): int { return 1; } }".into(),
            "Abort.panic(\"no\")",
        ),
        (
            "import Acme.Shop;",
            "class Shop { public static function total(): int { return 2; } }".into(),
            "Shop.total()",
        ),
    ] {
        let body = format!("Output.printLine(\"{{{body}}}\");");
        let e = refused(&entry(imports, &decls, &body), &lib);
        assert!(e.contains("E-IMPORT-SHADOW"), "{imports} {decls}: {e}");
        assert!(e.contains("Module;`, or rename the type"), "{imports}: {e}");
    }
}

/// A file has the types of its whole package.
#[test]
fn a_module_import_may_not_take_the_name_of_a_type_of_the_package() {
    let e = refused(
        &entry("import Acme.Lib.go;", "", r#"Output.printLine("{go()}");"#),
        &[
            ("Acme/Lib/Math.phg", "package Acme.Lib;\npublic class Math { public static function abs(int x): int { return 5; } }"),
            ("Acme/Lib/go.phg", "package Acme.Lib;\nimport Core.Math;\nfunction go(): int { return Math.abs(-7); }"),
        ],
    );
    assert!(e.contains("E-IMPORT-SHADOW"), "{e}");
}

/// The alias the message proposes.
#[test]
fn an_aliased_module_and_a_type_of_its_name_live_in_one_file() {
    agrees(
        &entry(
            "import Core.Math as MathModule;",
            "class Math { public static function abs(int x): int { return 42; } }",
            r#"Output.printLine("{Math.abs(-1)} {Math::abs(-1)} {MathModule.abs(-1)}");"#,
        ),
        &[],
        "42 42 1\n",
    );
}

/// A module whose main type has its name is one import, not two.
#[test]
fn a_module_and_its_own_type_share_one_import() {
    agrees(
        &entry(
            "import Core.Json; import Core.Regex; import Core.Result;",
            "function ok(): Result<int, string> { return new Result.Success(1); }",
            r#"Regex r = Regex.compile("a"); Output.printLine("{Regex.matches(r, "cat")} {Json.stringify(new Json.Int(3))}"); Output.printLine(match (ok()) { Result.Success(n) => "ok {n}", Result.Failure(e) => e, });"#,
        ),
        &[],
        "true 3\nok 1\n",
    );
}

/// Two members of one group with one problem each: each is reported once, under its own name.
#[test]
fn a_group_of_variant_imports_reports_each_clash_once() {
    let e = refused(
        &entry(
            "import Core.Result; import Core.Result.{ Success, Failure };",
            "class Success {} class Failure {} function g(Result<int, string> r): void {}",
            r#"var a = new Success(); var b = new Failure(); Output.printLine("x");"#,
        ),
        &[],
    );
    assert_eq!(e.matches("E-IMPORT-CONFLICT").count(), 2, "{e}");
    for variant in ["Success", "Failure"] {
        let hint = format!("`import Core.Result.{variant} as My{variant};`");
        assert_eq!(e.matches(&hint).count(), 1, "{e}");
    }
}

/// An enum private to another file of the package names no variant here.
#[test]
fn a_private_enum_of_another_file_leaves_a_variant_import_alone() {
    let lib = [
        ("Acme/Lib/job.phg", "package Acme.Lib;\nprivate enum Job { Success(int z), Lost }\nfunction job(): int { return match (new Job.Success(4)) { Job.Success(z) => z, Job.Lost() => 0, }; }"),
        ("Acme/Lib/make.phg", "package Acme.Lib;\nimport Core.Result; import Core.Result.Success;\nfunction make(): Result<int, string> { return new Success(job()); }"),
    ];
    agrees(
        &entry(
            "import Acme.Lib.make; import Core.Result;",
            "",
            r#"Output.printLine(match (make()) { Result.Success(n) => "ok {n}", Result.Failure(e) => e, });"#,
        ),
        &lib,
        "ok 4\n",
    );
}
