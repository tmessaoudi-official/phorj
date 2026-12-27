//! The types, enum variants and fault intrinsics of the standard library, and its `Http` router: each is
//! a name in the file that imports it, and in no other file.

use super::{agrees, entry, refused};

/// The router and the server belong to the library's `Http`, not to a class of the user's with that name.
#[test]
fn a_user_class_named_http_is_an_ordinary_class() {
    agrees(
        &entry(
            "",
            "class Http { public static function serve(int x): int { return x + 1; }
public static function autoRouter(): int { return 9; } }",
            r#"Output.printLine("{Http.serve(1)} {Http.autoRouter()}");"#,
        ),
        &[],
        "2 9\n",
    );
}

const ROUTES: (&str, &str) = (
    "Acme/Web/routes.phg",
    "package Acme.Web;
import Core.Http; import Core.Http.Request; import Core.Http.Response; import Core.Http.Route; import Core.Http.Router;
#[Route(\"GET\", \"/\")] function home(Request r): Response { return Response.text(200, \"home\"); }
function table(): Router { return Http.autoRouter(); }",
);

#[test]
fn the_router_is_built_only_where_http_is_imported() {
    let uses = r#"var r = table(); if (var q = Request.parse(b"GET / HTTP/1.1\x0d\x0aHost: x\x0d\x0a\x0d\x0a")) { Output.printLine("{r.handle(q).status}"); }"#;
    let imports = "import Acme.Web.table; import Core.Http.Request;";
    agrees(&entry(imports, "", uses), &[ROUTES], "200\n");
    let own = uses.replace("table()", "Http.autoRouter()");
    let e = refused(
        &entry(
            "import Acme.Web.table; import Core.Http.Request;",
            "function f(): void { var t = table(); }",
            &own,
        ),
        &[ROUTES],
    );
    assert!(e.contains("autoRouter"), "{e}");
}

/// Under an alias, `Http` is the alias.
#[test]
fn the_router_is_built_under_the_name_the_file_gives_http() {
    let main = |call: &str| {
        entry(
            "import Core.Http as Web; import Core.Http.Request; import Core.Http.Response; import Core.Http.Route; import Core.Http.Router;",
            "#[Route(\"GET\", \"/\")] function home(Request r): Response { return Response.text(200, \"home\"); }
function table(): Router { return Web.autoRouter(); }",
            &format!(
                r#"var r = {call}; if (var q = Request.parse(b"GET / HTTP/1.1\x0d\x0aHost: x\x0d\x0a\x0d\x0a")) {{ Output.printLine("{{r.handle(q).status}}"); }}"#
            ),
        )
    };
    agrees(&main("table()"), &[], "200\n");
    let e = refused(&main("Http.autoRouter()"), &[]);
    assert!(e.contains("autoRouter"), "{e}");
}

const WAIT: (&str, &str) = (
    "Acme/Lib/wait.phg",
    "package Acme.Lib;
import Core.Time.Duration;
function wait(int n): int { return new Duration(n).toMilliseconds(); }",
);

#[test]
fn a_library_type_imported_by_another_file_is_not_a_name_here() {
    let uses =
        r#"Duration d = new Duration(5); Output.printLine("{wait(2) + d.toMilliseconds()}");"#;
    let imports = "import Acme.Lib.wait;";
    agrees(
        &entry(&format!("{imports} import Core.Time.Duration;"), "", uses),
        &[WAIT],
        "7\n",
    );
    let e = refused(&entry(imports, "", uses), &[WAIT]);
    assert!(e.contains("E-INJECTED-TYPE-BARE"), "{e}");
}

#[test]
fn a_fault_intrinsic_imported_by_another_file_is_not_a_name_here() {
    let lib = [(
        "Acme/Lib/need.phg",
        "package Acme.Lib;
import Core.Abort.panic; import Core.Assert;
function need(int n): int { Assert.assert(n > 0); if (n > 9) { panic(\"big\"); } return n; }",
    )];
    let ok = r#"Output.printLine("{need(3)}");"#;
    agrees(&entry("import Acme.Lib.need;", "", ok), &lib, "3\n");
    for (call, name) in [
        (r#"panic("no");"#, "panic"),
        ("Assert.assert(true);", "Assert.assert"),
    ] {
        let e = refused(
            &entry("import Acme.Lib.need;", "", &format!("{ok} {call}")),
            &lib,
        );
        assert!(e.contains("E-UNIMPORTED") && e.contains(name), "{e}");
    }
}

const HALF: (&str, &str) = (
    "Acme/Lib/half.phg",
    "package Acme.Lib;
import Core.Option; import Core.Option.Some; import Core.Option.None;
function half(int n): Option<int> { if (n % 2 == 0) { return new Some(n / 2); } return new None(); }",
);

/// Each file imports the variants it names, under the names it likes.
#[test]
fn two_files_import_one_variant() {
    for (import, some) in [
        ("import Core.Option.Some;", "Some"),
        ("import Core.Option.Some as Got;", "Got"),
    ] {
        agrees(
            &entry(
                &format!("import Acme.Lib.half; {import} import Core.Option.None;"),
                "",
                &format!(
                    r#"for (int i in [4, 5]) {{ Output.printLine(match (half(i)) {{ {some}(n) => "half {{n}}", None() => "odd", }}); }}"#
                ),
            ),
            &[HALF],
            "half 2\nodd\n",
        );
    }
    // One name, a different variant in each file.
    agrees(
        &entry(
            "import Acme.Lib.half; import Core.Option.Some as Got; import Core.Option.None; import Core.Result; import Core.Result.Success as Some;",
            "function ok(): Result<int, string> { return new Some(1); }",
            r#"Output.printLine(match (ok()) { Some(n) => "ok {n}", default => "no", }); Output.printLine(match (half(8)) { Got(n) => "half {n}", None() => "odd", });"#,
        ),
        &[HALF],
        "ok 1\nhalf 4\n",
    );
}

#[test]
fn a_variant_imported_by_another_file_is_not_a_name_here() {
    let e = refused(
        &entry(
            "import Acme.Lib.half; import Core.Option;",
            "function f(): Option<int> { return new Some(1); }",
            r#"Output.printLine("{half(2) == f()}");"#,
        ),
        &[HALF],
    );
    assert!(e.contains("E-INJECTED-VARIANT-BARE"), "{e}");
}

/// The name an import gives a variant is free only when the file has no type and no variant of that name:
/// its own, of its package, or imported.
#[test]
fn an_imported_variant_takes_no_name_of_the_file() {
    let job = |enums: &str| format!("package Acme.Lib;\n{enums} {{ Success(int code), Lost() }}");
    let lib = job("enum Job");
    let lib = [("Acme/Lib/Job.phg", lib.as_str())];
    let uses = r#"Output.printLine("{new Success(1) == new Success(1)}");"#;
    for (imports, decls) in [
        (
            "import Acme.Lib.Job; import Core.Result.Success;",
            "function f(Job j): void {}",
        ),
        (
            "import Acme.Lib.Job as Success; import Core.Result.Success;",
            "function f(Success j): void {}",
        ),
        (
            "import Core.Result.Success;",
            "enum Job { Success(int code), Lost() }",
        ),
        ("import Core.Result.Success;", "class Success {}"),
        (
            "import Core.Result.Success; import Core.Option.Some as Success;",
            "",
        ),
        (
            "import Core.Result.Success as Duration; import Core.Time.Duration;",
            "function f(Duration d): void {}",
        ),
    ] {
        let imports = format!("{imports} import Core.Result; import Core.Option;");
        let decls = format!("{decls} function g(Result<int, string> r, Option<int> o): void {{}}");
        let e = refused(&entry(&imports, &decls, uses), &lib);
        assert!(e.contains("E-IMPORT-CONFLICT"), "{imports}: {e}");
    }
}

/// A refused import qualifies nothing: what the file does with its own type is not reported as well.
#[test]
fn a_refused_variant_import_is_the_only_error() {
    let e = refused(
        &entry(
            "import Core.Result; import Core.Result.Success;",
            "class Success { public function n(): int { return 1; } }
function g(Result<int, string> r): void {}",
            r#"var s = new Success(); Output.printLine("{s.n()}");"#,
        ),
        &[],
    );
    assert_eq!(e.matches("error at").count(), 1, "{e}");
}

/// What the library declares takes no name: a type this file does not import, or a variant of one it does
/// (such a variant is always written with its enum).
#[test]
fn a_variant_import_may_use_a_name_of_the_library() {
    agrees(
        &entry(
            "import Acme.Lib.wait; import Core.Decimal.RoundingMode; import Core.Result; import Core.Result.Success as HalfUp; import Core.Result.Failure as Duration;",
            "function ok(int n): Result<int, string> { if (n > 0) { return new HalfUp(n); } return new Duration(\"none\"); }
function up(RoundingMode m): bool { return match (m) { RoundingMode.HalfUp() => true, default => false, }; }",
            r#"for (int i in [0, 3]) { Output.printLine(match (ok(i)) { HalfUp(n) => "ok {n}", Duration(e) => e, }); } Output.printLine("{up(new RoundingMode.HalfUp())} {wait(2)}");"#,
        ),
        &[WAIT],
        "none\nok 3\ntrue 2\n",
    );
}

#[test]
fn an_imported_variant_is_one_inside_another_pattern() {
    agrees(
        &entry(
            "import Core.Option; import Core.Result; import Core.Result.Success;",
            "class Box { constructor(public Result<int, string> r) {} }
function ok(int n): Result<int, string> { return new Success(n); }
function inner(Option<Result<int, string>> o): int { return match (o) { Option.Some(Success(n)) => n, default => 0, }; }
function field(Box b): int { return match (b) { Box { r: Success(n) } => n, default => 0, }; }",
            r#"Output.printLine("{inner(new Option.Some(ok(5)))} {field(new Box(ok(6)))}");"#,
        ),
        &[],
        "5 6\n",
    );
}

/// A class of the program's own may have the name of an intrinsic's module.
#[test]
fn a_user_class_named_assert_is_an_ordinary_class() {
    agrees(
        &entry(
            "",
            "class Assert { public static function assert(int x): int { return x + 1; } }",
            r#"Output.printLine("{Assert.assert(1)}");"#,
        ),
        &[],
        "2\n",
    );
}

/// An enum of another file with a variant of the same name takes nothing from the imported one.
#[test]
fn an_imported_variant_wins_over_an_enum_of_another_file() {
    let lib = [(
        "Acme/Lib/done.phg",
        "package Acme.Lib;
private enum Job { Success(int code), Lost }
function done(): string { return match (new Success(4)) { Success(c) => \"job {c}\", Lost() => \"lost\", }; }",
    )];
    agrees(
        &entry(
            "import Acme.Lib.done; import Core.Result; import Core.Result.Success; import Core.Result.Failure;",
            "function ok(): Result<int, string> { return new Success(1); }",
            r#"Output.printLine(match (ok()) { Success(n) => "ok {n}", Failure(e) => e, }); Output.printLine(done());"#,
        ),
        &lib,
        "ok 1\njob 4\n",
    );
}
