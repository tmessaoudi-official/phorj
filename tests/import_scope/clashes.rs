//! One name for a module and for a type of the file.

use super::{agrees, entry, load, refused};
use phorj::cli;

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
            "import Core.Math as Duration; import Core.Time.Duration;",
            String::new(),
            "Duration.abs(-1)",
        ),
        (
            "import Core.Process as Date; import Core.Time.Date;",
            String::new(),
            "Date.which(\"sh\") == null",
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

/// The last of two modules under one name took every call, and nothing said so.
#[test]
fn two_modules_may_not_share_one_name() {
    let lib = [(
        "Acme/String/size.phg",
        "package Acme.String;\nfunction size(): int { return 5; }",
    )];
    for (imports, body, hint) in [
        (
            "import Core.Json; import Core.List as Json;",
            "Json.length([1])",
            "`import Core.List as ListModule;`",
        ),
        (
            "import Core.List as Json; import Core.Json;",
            "Json.stringify(new Json.Int(3))",
            "`import Core.Json as JsonModule;`",
        ),
        (
            "import Core.String as Tool; import Core.List as Tool;",
            "Tool.length([1])",
            "`import Core.List as ListModule;`",
        ),
        (
            "import Core.String; import Acme.String;",
            "String.size()",
            "`import Acme.String as StringModule;`",
        ),
        // `Core.Assert` takes no alias.
        (
            "import Core.List as Assert; import Core.Assert;",
            "1}\"); Assert.assert(true); Output.printLine(\"{2",
            "`import Core.List as ListModule;`",
        ),
        (
            "import Core.Assert; import Core.List as Assert;",
            "1}\"); Assert.assert(true); Output.printLine(\"{2",
            "`import Core.List as ListModule;`",
        ),
    ] {
        let body = format!("Output.printLine(\"{{{body}}}\");");
        let e = refused(&entry(imports, "", &body), &lib);
        assert_eq!(e.matches("E-IMPORT-CONFLICT").count(), 1, "{imports}: {e}");
        assert!(!e.contains("E-IMPORT-SHADOW"), "{imports}: {e}");
        assert!(e.contains(hint), "{imports}: {e}");
    }
    // One name, one error: the class of that name is the next one to report.
    let e = refused(
        &entry(
            "import Core.String as Tool; import Core.List as Tool;",
            "class Tool { public static function a(): int { return 1; } }",
            r#"Output.printLine("{Tool.length([1])}");"#,
        ),
        &[],
    );
    assert_eq!(e.matches("E-IMPORT-").count(), 1, "{e}");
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
        let name = format!("variant binds `{variant}`, which already names a type");
        assert_eq!(e.matches(&name).count(), 1, "{e}");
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

/// A foreign class is ambient: a file of any package can write its name.
#[test]
fn a_module_import_may_not_take_the_name_of_a_foreign_class() {
    let (_dir, unit) = load(
        &entry("import Acme.Lib.go;", "", r#"Output.printLine("{go()}");"#),
        &[
            ("php.d.phg", "declare class Math { static function abs(int x): int; static function sq(int x): int; }"),
            ("Acme/Lib/go.phg", "package Acme.Lib;\nimport Core.Math;\nfunction go(): int { return Math.abs(-3); }"),
        ],
    );
    let e = cli::transpile_program(&unit.program, &unit.diag_src).unwrap_err();
    assert!(e.contains("E-IMPORT-SHADOW"), "{e}");
}

/// A file that declares nothing with a name is still a file of its package.
#[test]
fn a_file_of_tests_has_the_types_of_its_package() {
    let math = ("Acme/Lib/Math.phg", "package Acme.Lib;\npublic class Math { public static function abs(int x): int { return 42; } }");
    let test = |import: &str, call: &str| {
        let text = format!("package Acme.Lib;\nimport Core.Assert;\n{import}\ntest \"it\" {{ Assert.assert({call} == 3); }}");
        let (_dir, unit) = load(
            &entry(
                "import Acme.Lib.Math;",
                "",
                r#"Output.printLine("{Math.abs(-3)}");"#,
            ),
            &[math, ("Acme/Lib/goTest.phg", text.as_str())],
        );
        cli::check_program(&unit.program, &unit.diag_src)
    };
    let e = test("import Core.Math;", "Math.abs(-3)").unwrap_err();
    assert!(e.contains("E-IMPORT-SHADOW"), "{e}");
    test("import Core.Math as MathModule;", "MathModule.abs(-3)").expect("it checks");
}

/// The library's own imports are of its files: `Core.FileSystemModule` uses `Core.Bytes`.
#[test]
fn an_import_of_the_library_takes_no_name_of_the_program() {
    agrees(
        &entry(
            "import Core.FileSystemModule.FileSystem; import Core.FileSystemModule.FileSystemError;",
            "class Bytes { public int v = 7; }",
            r#"try { Output.printLine("{new Bytes().v} {FileSystem.exists("/")}"); } catch (FileSystemError e) { Output.printLine("no"); }"#,
        ),
        &[],
        "7 true\n",
    );
}

/// What the message proposes instead of an alias, for the modules an alias does not fully rename.
#[test]
fn a_member_import_lives_beside_a_type_of_the_module_name() {
    for (name, member, whole, decls, body, want) in [
        (
            "Abort",
            "panic",
            "Abort.panic",
            "",
            r#"if (1 > 2) { @("x"); } Output.printLine("{new Abort().v}");"#,
            "7\n",
        ),
        (
            "Assert",
            "assert",
            "Assert.assert",
            "",
            r#"@(1 < 2); Output.printLine("{new Assert().v}");"#,
            "7\n",
        ),
        (
            "DependencyInjection",
            "Injectable",
            "DependencyInjection.Injectable",
            "#[@] class A { public int v = 2; }",
            r#"Output.printLine("{new DependencyInjection().v} {new A().v}");"#,
            "7 2\n",
        ),
    ] {
        let program = |import: &str, used: &str| {
            let own = format!("class {name} {{ public int v = 7; }}");
            let decls = format!("{own} {}", decls.replace('@', used));
            entry(
                &format!("import Core.{import};"),
                &decls,
                &body.replace('@', used),
            )
        };
        let e = refused(&program(name, whole), &[]);
        let hint = format!(
            "import what you use of the module, `import Core.{name}.{member};`, or rename the type"
        );
        assert!(e.contains(&hint), "{name}: {e}");
        agrees(&program(&format!("{name}.{member}"), member), &[], want);
    }
}
