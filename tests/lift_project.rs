//! DEC-439 — the DIRECTORY lift: a PHP tree → a phorj project.
//!
//! Every test here is filesystem-driven, so they live in an integration test rather than a unit module.
//! Three of them exist because a review round found a real defect that no unit test would have caught:
//! silent overwrite on a name collision, a symlink cycle that never terminated, and PHP files invisible
//! to the report because they sat outside composer's autoload map.

use phorj::lift::project::{lift_directory, VendorMode};
use std::path::{Path, PathBuf};

/// A scratch directory that cleans itself up. Scoped by pid AND by a per-call counter, so neither two
/// concurrent test BINARIES nor two concurrent tests INSIDE one binary can collide.
///
/// The counter is the load-bearing half, and it was missing. pid-scoping alone made the path unique
/// across processes but SHARED across every test in the same binary that passed the same label — and
/// `framework_shaped_tree()` has five callers, all using `Tmp::new("framework")`. Because `new` starts
/// with `remove_dir_all`, a second test entering the fixture **deleted the first test's output
/// mid-run**. That surfaced in CI as two unrelated-looking failures in one job:
/// `a_declaring_file_outside_the_autoload_map_is_lifted` panicking with
/// `package dir: Os { code: 2, kind: NotFound }` (its `out/` had just been wiped) and
/// `a_front_controller_returning_a_closure_is_bootstrap_not_configuration` panicking with
/// `output directory … is not empty` (it inherited a sibling's `out/`).
///
/// It is a LATENT race, not a new bug: the same test code passed on the previous commit, and the
/// build-profile change that landed alongside it only shifted timing enough to lose the coin flip.
/// A test that passes because of scheduling luck is not a passing test.
struct Tmp(PathBuf);

impl Tmp {
    fn new(label: &str) -> Tmp {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("phorj_liftproj_{label}_{}_{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        Tmp(dir)
    }

    fn write(&self, rel: &str, contents: &str) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir -p");
        std::fs::write(&path, contents).expect("write");
        path
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// THE acceptance test for the whole slice: a cross-file `use` resolves once the tree is lifted as a
/// PROJECT. Single-file lifting could not do this — `import App.Support.Money;` was `E-MODULE-NOT-FOUND`
/// because one file cannot see its siblings.
#[test]
fn a_lifted_project_resolves_its_own_cross_file_imports() {
    let t = Tmp::new("xfile");
    t.write(
        "composer.json",
        r#"{ "name": "acme/blog", "autoload": { "psr-4": { "Acme\\Blog\\": "src/" } } }"#,
    );
    t.write(
        "src/Support/Money.php",
        "<?php\nnamespace Acme\\Blog\\Support;\nclass Money { public function show(): string { return \"m\"; } }\n",
    );
    t.write(
        "src/Entity/Post.php",
        "<?php\nnamespace Acme\\Blog\\Entity;\nuse Acme\\Blog\\Support\\Money;\nclass Post { public function d(Money $m): string { return $m->show(); } }\n",
    );
    t.write(
        "src/index.php",
        "<?php\nnamespace Acme\\Blog;\nuse Acme\\Blog\\Entity\\Post;\n$p = new Post();\necho \"ok\\n\";\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");

    // The entry becomes `package Main;` at the source root. Not cosmetic: a dotted package must sit in a
    // matching subdirectory (`E-PKG-PATH`), so an entry left in its namespace package makes the whole
    // project fail to LOAD.
    let main = out.join("src/main.phg");
    assert!(main.is_file(), "expected src/main.phg");
    assert!(read(&main).contains("package Main;"), "{}", read(&main));

    // …and the whole project type-checks, which is the thing single-file lifting could not achieve.
    let unit = phorj::loader::load(&main).expect("the lifted project loads");
    phorj::cli::check_and_expand(&unit.program, &unit.diag_src)
        .expect("the lifted project type-checks");
}

/// `vendor/` is never walked — lifting a dependency tree is explicitly not what a directory lift does.
#[test]
fn vendor_is_never_walked() {
    let t = Tmp::new("vendor");
    t.write("src/Own.php", "<?php\nclass Own {}\n");
    t.write("vendor/acme/lib/Dep.php", "<?php\nclass Dep {}\n");
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(
        !report.contains("Dep.php"),
        "a vendor file must not even be listed:\n{report}"
    );
}

/// Files outside composer's autoload map must be NAMED, not silently ignored. Before this, the report
/// counted "files I looked at" and called it "files that exist" — on a Symfony-shaped tree, 8 PHP files
/// present and 4 examined.
///
/// `bin/console` is the sharp case: it has NO extension, so only a content check can see it at all.
#[test]
fn files_outside_the_autoload_map_are_reported_including_extensionless_ones() {
    let t = Tmp::new("outside");
    t.write(
        "composer.json",
        r#"{ "name": "acme/app", "autoload": { "psr-4": { "App\\": "src/" } } }"#,
    );
    t.write("src/Thing.php", "<?php\nnamespace App;\nclass Thing {}\n");
    t.write("public/index.php", "<?php\nrequire __DIR__.'/x.php';\n");
    t.write("bin/console", "#!/usr/bin/env php\n<?php\necho 1;\n");
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(report.contains("public/index.php"), "{report}");
    assert!(
        report.contains("bin/console"),
        "an extensionless PHP file must be found by CONTENT:\n{report}"
    );
}

/// A Symfony/Laravel-shaped tree: the files OUTSIDE `autoload.psr-4` are the whole point of DEC-439 part 2,
/// and they do not all deserve the same fate. Written as one fixture rather than four because what is being
/// tested is precisely that ONE content rule sorts them correctly — checking each in isolation would hide a
/// rule that only works when nothing else is present.
fn framework_shaped_tree() -> Tmp {
    let t = Tmp::new("framework");
    t.write(
        "composer.json",
        r#"{ "name": "acme/site", "autoload": { "psr-4": { "App\\": "src/" } }, "bin": ["bin/console"] }"#,
    );
    t.write(
        "src/Entity/Post.php",
        "<?php\nnamespace App\\Entity;\nclass Post { public function title(): string { return \"t\"; } }\n",
    );
    // Doctrine's migrations sit outside the autoload map, yet they ARE the app's own classes.
    t.write(
        "migrations/Version20260805.php",
        "<?php\nnamespace DoctrineMigrations;\nclass Version20260805 { public function up(): string { return \"sql\"; } }\n",
    );
    // Symfony's front controller: a top-level `return` — but of a CLOSURE, which is a factory, not data.
    t.write(
        "public/index.php",
        "<?php\nreturn function (array $context) { return new \\App\\Kernel(); };\n",
    );
    // A console entry: no extension at all, and declared under composer's `bin` key.
    t.write(
        "bin/console",
        "#!/usr/bin/env php\n<?php\nrequire dirname(__DIR__).'/vendor/autoload.php';\necho \"c\\n\";\n",
    );
    // Configuration expressed as PHP: a top-level `return` of data.
    t.write(
        "config/framework.php",
        "<?php\nreturn [ 'secret' => 'x', 'http_method_override' => false ];\n",
    );
    t
}

/// Row of the glue table for `rel`, if it is there at all.
fn glue_row(report: &str, rel: &str) -> Option<String> {
    report
        .lines()
        .find(|l| l.starts_with(&format!("| `{rel}` |")))
        .map(str::to_string)
}

/// A file outside composer's autoload map that DECLARES a class is the app's own code and must be lifted —
/// Doctrine's `migrations/` is the case that matters, and no rule anywhere names Doctrine.
#[test]
fn a_declaring_file_outside_the_autoload_map_is_lifted() {
    let t = framework_shaped_tree();
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(
        glue_row(&report, "migrations/Version20260805.php").is_none(),
        "a migration declares a class — it is code, not glue:\n{report}"
    );
    let mut found = String::new();
    for e in std::fs::read_dir(out.join("src/DoctrineMigrations")).expect("package dir") {
        found.push_str(&read(&e.expect("entry").path()));
    }
    assert!(
        found.contains("class Version20260805"),
        "the migration must be lifted:\n{found}"
    );
}

/// PHP configuration is DATA, and the report must name the phorj thing that replaces it rather than say
/// "not examined".
#[test]
fn a_php_config_file_is_reported_with_its_phorj_counterpart() {
    let t = framework_shaped_tree();
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    let row = glue_row(&report, "config/framework.php").unwrap_or_else(|| {
        panic!("config/framework.php must be in the glue table:\n{report}");
    });
    assert!(row.contains("configuration"), "{row}");
    assert!(row.contains("#[Config]"), "{row}");
}

/// A front controller returning a CLOSURE is a factory, not configuration. Both shapes are a top-level
/// `return`, so a rule that stopped at "has a top-level return" told a Symfony developer to re-express their
/// front controller as typed configuration — wrong advice, confidently given.
#[test]
fn a_front_controller_returning_a_closure_is_bootstrap_not_configuration() {
    let t = framework_shaped_tree();
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    let row = glue_row(&report, "public/index.php").unwrap_or_else(|| {
        panic!("public/index.php must be in the glue table:\n{report}");
    });
    assert!(
        row.contains("bootstrap"),
        "a closure factory is bootstrap, not configuration:\n{row}"
    );
    assert!(row.contains("#[Entry"), "{row}");
}

/// A `bin` entry is an executable SCRIPT, so it must be classified like every other non-code file — not fed
/// to the lifter to fail on its `require`. composer's `bin` key declares what a file IS FOR, and that is not
/// the same claim as `autoload`'s "this is my code".
#[test]
fn a_composer_bin_script_is_classified_rather_than_lift_attempted() {
    let t = framework_shaped_tree();
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    let row = glue_row(&report, "bin/console")
        .unwrap_or_else(|| panic!("bin/console must be in the glue table:\n{report}"));
    assert!(row.contains("bootstrap"), "{row}");
    assert!(
        !report.contains("lift parse error"),
        "a console script must not be lift-attempted at all:\n{report}"
    );
}

/// A tree whose PHP is ALL bootstrap and configuration is a real PHP app with nothing to lift — a different
/// answer from "there is no PHP here", and reporting them identically would send the developer looking for a
/// missing file that is not missing.
///
/// `composer.json` is required for this shape to arise at all: with none, there is no autoload surface, so
/// nothing is "outside" it and the whole tree is app code by design (a plain PHP folder is a valid input, and
/// a top-level script there is the ENTRY, not glue).
#[test]
fn a_tree_of_only_glue_is_refused_with_that_reason() {
    let t = Tmp::new("allglue");
    t.write(
        "composer.json",
        r#"{ "name": "acme/empty", "autoload": { "psr-4": { "App\\": "src/" } } }"#,
    );
    t.write("src/.gitkeep", "");
    t.write("public/index.php", "<?php\necho 1;\n");
    t.write("config/app.php", "<?php\nreturn ['a' => 1];\n");
    let err = lift_directory(&t.0, &t.path("out"), VendorMode::Report)
        .expect_err("a glue-only tree must be refused");
    assert!(
        err.contains("not one of them is application code to lift"),
        "{err}"
    );
    assert!(
        !err.contains("no `.php` files found"),
        "there ARE php files — saying otherwise is a lie:\n{err}"
    );
}

/// Test code declared by `autoload-dev` is REPORTED, not lifted (DEC-439 part 3, developer-ruled).
///
/// A PHPUnit class declares a class, so content classification alone calls it code and lifts it — producing a
/// draft whose `extends \PHPUnit\Framework\TestCase` and `assertSame` reference a framework that will never be
/// ported, plus a pile of unresolvable symbols in `VENDOR-REPORT.md`. phorj has its own `phg test` surface, so
/// the honest answer is to name them and point there.
///
/// Note what decides this: composer's OWN `autoload-dev` declaration, which is machine-readable metadata —
/// not a path named `tests/`. The no-hardcoded-framework-paths rule is intact.
#[test]
fn test_code_declared_by_autoload_dev_is_reported_rather_than_lifted() {
    let t = Tmp::new("devtests");
    t.write(
        "composer.json",
        r#"{ "name": "acme/t",
             "autoload": { "psr-4": { "App\\": "src/" } },
             "autoload-dev": { "psr-4": { "App\\Tests\\": "tests/" } } }"#,
    );
    t.write(
        "src/Post.php",
        "<?php\nnamespace App;\nclass Post { public function t(): string { return \"t\"; } }\n",
    );
    t.write(
        "tests/PostTest.php",
        "<?php\nnamespace App\\Tests;\nclass PostTest { public function testT(): string { return \"x\"; } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");

    assert!(
        !out.join("src/App/Tests").exists(),
        "a test class must not be lifted into the project"
    );
    let report = read(&out.join("LIFT-REPORT.md"));
    let row = glue_row(&report, "tests/PostTest.php")
        .unwrap_or_else(|| panic!("tests/PostTest.php must be reported:\n{report}"));
    assert!(row.contains("test"), "{row}");
    assert!(
        row.contains("phg test"),
        "the counterpart must be phorj's own test surface:\n{row}"
    );
    // …and the app's own code still lifts, so the exclusion is scoped to the dev surface.
    assert!(out.join("src/App/Post.phg").is_file(), "App\\Post was lost");
}

/// Dropping `autoload-dev` from the WALK must not drop it from namespace recognition: a reference into the
/// test namespace is still the app's own, so reporting it as a composer dependency would be wrong.
#[test]
fn a_dev_namespace_reference_is_not_reported_as_vendor() {
    let t = Tmp::new("devns");
    t.write(
        "composer.json",
        r#"{ "name": "acme/n",
             "autoload": { "psr-4": { "App\\": "src/" } },
             "autoload-dev": { "psr-4": { "App\\Tests\\": "tests/" } } }"#,
    );
    t.write(
        "src/Uses.php",
        "<?php\nnamespace App;\nuse App\\Tests\\Fixture;\nclass Uses { public function f(Fixture $x): string { return \"u\"; } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    let vendor = read(&out.join("VENDOR-REPORT.md"));
    assert!(
        !vendor.contains("App\\Tests\\Fixture"),
        "a dev-namespace symbol is the app's own, not vendor:\n{vendor}"
    );
}

/// Two sources mapping to the same package AND stem used to overwrite each other, and the summary still
/// said "lifted 2/2" — a silent data loss. Legacy PHP hits this constantly: every namespace-less file
/// lands in `package Main` and collides on its bare stem.
#[test]
fn a_destination_collision_renames_rather_than_overwriting() {
    let t = Tmp::new("collide");
    t.write(
        "composer.json",
        r#"{ "name": "acme/coll", "autoload": { "psr-4": { "App\\": "src/" } } }"#,
    );
    t.write(
        "src/A/Helper.php",
        "<?php\nnamespace App;\nclass FromA { public function w(): string { return \"A\"; } }\n",
    );
    t.write(
        "src/B/Helper.php",
        "<?php\nnamespace App;\nclass FromB { public function w(): string { return \"B\"; } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");

    // BOTH classes must survive somewhere under the package directory.
    let dir = out.join("src/App");
    let mut bodies = String::new();
    for e in std::fs::read_dir(&dir).expect("read_dir") {
        bodies.push_str(&read(&e.expect("entry").path()));
    }
    assert!(bodies.contains("class FromA"), "FromA was lost:\n{bodies}");
    assert!(bodies.contains("class FromB"), "FromB was lost:\n{bodies}");
    // …and the rename is reported, because the draft is not where a reader would look for it.
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(
        report.contains("renamed to avoid a collision"),
        "the rename must be disclosed:\n{report}"
    );
}

/// A symlinked cycle must terminate. A depth cap alone does NOT achieve that — the cycle re-walks the whole
/// subtree at every level, so bounded depth is still exponential; directory symlinks are skipped instead.
/// [Measured: with the cap alone this ran until killed at 30s and reported 41 files for a 1-file tree.]
#[test]
#[cfg(unix)]
fn a_symlink_cycle_terminates() {
    let t = Tmp::new("cycle");
    t.write("src/X.php", "<?php\nclass X {}\n");
    std::os::unix::fs::symlink("..", t.path("src/up")).expect("symlink");
    let out = t.path("out");
    let summary = lift_directory(&t.0, &out, VendorMode::Report).expect("lifts");
    assert!(
        summary.contains("lifted 1/1"),
        "the cycle inflated the file count:\n{summary}"
    );
}

/// `--vendor=stub` is RULED but not implemented. It must refuse with the reason rather than silently
/// behaving like the default — a flag that quietly does something else is worse than one that says
/// "not yet".
#[test]
fn vendor_stub_refuses_with_a_reason_rather_than_silently_reporting() {
    let t = Tmp::new("stub");
    t.write("src/X.php", "<?php\nclass X {}\n");
    let err = lift_directory(&t.0, &t.path("out"), VendorMode::Stub)
        .expect_err("--vendor=stub must refuse");
    assert!(err.contains("not implemented yet"), "{err}");
    assert!(err.contains("ruled but not implemented"), "{err}");
}

/// A directory lift writes a whole tree, so it must not overwrite an existing one.
#[test]
fn a_non_empty_output_directory_is_refused() {
    let t = Tmp::new("nonempty");
    t.write("src/X.php", "<?php\nclass X {}\n");
    t.write("out/keep.txt", "important");
    let err = lift_directory(&t.0, &t.path("out"), VendorMode::Report)
        .expect_err("a non-empty output must be refused");
    assert!(err.contains("not empty"), "{err}");
}

/// A tree with no PHP at all is a loud error, not an empty project.
#[test]
fn a_tree_with_no_php_is_refused() {
    let t = Tmp::new("nophp");
    t.write("README.md", "# nothing here");
    let err = lift_directory(&t.0, &t.path("out"), VendorMode::Report)
        .expect_err("no PHP must be refused");
    assert!(err.contains("no `.php` files found"), "{err}");
}

/// A namespaced tree whose enum has methods — scout's `Rent/Core/Tenure.php` shape (row 5i).
fn enum_methods_tree(label: &str) -> Tmp {
    let t = Tmp::new(label);
    t.write(
        "composer.json",
        r#"{ "name": "acme/rent", "autoload": { "psr-4": { "Rent\\": "src/" } } }"#,
    );
    t.write(
        "src/Support/Label.php",
        "<?php\nnamespace Rent\\Support;\nclass Label { public function text(): string { return \"label\"; } }\n",
    );
    // `isExcluded` is an INSTANCE method (UFCS at the call site), `fallback` a STATIC one whose body
    // echoes (so it needs `Core.Output`), and `describe` is the only user of `Label` — so its `use`
    // import must follow it into the companion and must NOT stay behind in `Tenure.phg`, where it
    // would be `E-UNUSED-IMPORT`.
    t.write(
        "src/Core/Tenure.php",
        "<?php\nnamespace Rent\\Core;\nuse Rent\\Support\\Label;\nenum Tenure: string {\n    case LLI = 'LLI';\n    case PLAI = 'PLAI';\n    public function isExcluded(): bool {\n        return match ($this) {\n            self::PLAI => true,\n            default => false,\n        };\n    }\n    public static function fallback(): self {\n        echo \"fallback\\n\";\n        return self::PLAI;\n    }\n    public static function describe(Label $l): string { return $l->text(); }\n}\n",
    );
    t.write(
        "src/Core/Policy.php",
        "<?php\nnamespace Rent\\Core;\nuse Rent\\Support\\Label;\nclass Policy {\n    public function verdict(): string {\n        $t = Tenure::fallback();\n        if ($t->isExcluded()) {\n            return Tenure::describe(new Label());\n        }\n        return \"ok\";\n    }\n}\n",
    );
    t.write(
        "src/index.php",
        "<?php\nnamespace Rent;\nuse Rent\\Core\\Policy;\n$p = new Policy();\necho $p->verdict() . \"\\n\";\n",
    );
    t
}

/// Scout row 5i (DEC-526). DEC-509 lowers an enum method to a public free function, and beside the
/// public enum that is `E-FILE-MIXED-PUBLIC` in every package but `Main`: the lifted project failed
/// to check the moment an enum with methods sat in a namespace — which is every real PHP enum. The
/// lowered functions now land in a sibling `<Enum>Functions.phg` in the same package, each file with
/// exactly the imports it uses, and a same-package caller reaches them by UFCS or a plain call.
#[test]
fn lowered_enum_methods_land_in_a_sibling_functions_file() {
    let t = enum_methods_tree("enumfns");
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");

    let enum_file = read(&out.join("src/Rent/Core/Tenure.phg"));
    let fns_file = read(&out.join("src/Rent/Core/TenureFunctions.phg"));
    assert!(enum_file.contains("enum Tenure"), "{enum_file}");
    assert!(
        !enum_file.contains("function "),
        "the lowered functions stayed beside the enum:\n{enum_file}"
    );
    assert!(
        !enum_file.contains("import "),
        "an import used only by a lowered method stayed behind:\n{enum_file}"
    );
    assert!(fns_file.contains("package Rent.Core;"), "{fns_file}");
    assert!(
        fns_file.contains("function isExcluded(Tenure tenure)"),
        "{fns_file}"
    );
    assert!(fns_file.contains("function fallback()"), "{fns_file}");
    assert!(fns_file.contains("import Core.Output;"), "{fns_file}");
    assert!(
        fns_file.contains("import Rent.Support.Label;"),
        "{fns_file}"
    );
    assert!(
        fns_file.contains("from `src/Core/Tenure.php`"),
        "the companion must name the PHP it answers to:\n{fns_file}"
    );

    let unit = phorj::loader::load(&out.join("src/main.phg")).expect("the lifted project loads");
    phorj::cli::check_and_expand(&unit.program, &unit.diag_src)
        .expect("the lifted project type-checks");
}

/// `package Main` may mix a public type with public functions, and an un-namespaced PHP file lifts
/// there — so the split is not applied and the draft keeps its single-file shape.
#[test]
fn an_enum_in_package_main_keeps_its_functions_beside_it() {
    let t = Tmp::new("enummain");
    t.write(
        "src/Tenure.php",
        "<?php\nenum Tenure: string {\n    case LLI = 'LLI';\n    public function isLli(): bool { return $this === self::LLI; }\n}\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let merged = read(&out.join("src/Tenure.phg"));
    assert!(merged.contains("enum Tenure"), "{merged}");
    assert!(merged.contains("function isLli(Tenure tenure)"), "{merged}");
    assert!(!out.join("src/TenureFunctions.phg").exists());
}

/// A PHP file already named `TenureFunctions.php` must not be overwritten by `Tenure.php`'s companion:
/// the companion goes through the same collision guard as every draft, and the rename is reported.
#[test]
fn a_companion_colliding_with_a_real_file_is_renamed_not_overwritten() {
    let t = enum_methods_tree("enumcoll");
    t.write(
        "src/Core/TenureFunctions.php",
        "<?php\nnamespace Rent\\Core;\nclass Keep { public function k(): string { return \"kept\"; } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let mut bodies = String::new();
    for e in std::fs::read_dir(out.join("src/Rent/Core")).expect("read_dir") {
        bodies.push_str(&read(&e.expect("entry").path()));
    }
    assert!(
        bodies.contains("class Keep"),
        "the real file was lost:\n{bodies}"
    );
    assert!(
        bodies.contains("function isExcluded"),
        "the companion was lost:\n{bodies}"
    );
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(report.contains("renamed to avoid a collision"), "{report}");
}

/// An ENTRY file is re-packaged as `Main`, so an enum with methods inside it keeps its functions
/// beside it — a companion left in the original package would belong to no enum at all.
#[test]
fn an_enum_in_the_entry_file_is_not_split() {
    let t = Tmp::new("enumentry");
    t.write(
        "src/index.php",
        "<?php\nnamespace Rent;\nenum Tenure: string {\n    case LLI = 'LLI';\n    public function isLli(): bool { return $this === self::LLI; }\n}\necho \"ok\\n\";\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let main = read(&out.join("src/main.phg"));
    assert!(main.contains("package Main;"), "{main}");
    assert!(main.contains("function isLli(Tenure tenure)"), "{main}");
    assert!(!out.join("src/Rent/TenureFunctions.phg").exists());
    let unit = phorj::loader::load(&out.join("src/main.phg")).expect("loads");
    phorj::cli::check_and_expand(&unit.program, &unit.diag_src).expect("type-checks");
}

/// A `catch` inside a lowered enum method needs `Core.ErrorModule` — in the COMPANION, where the
/// method went. Left in the enum's own file it would be `E-UNUSED-IMPORT`, a hard error.
#[test]
fn an_error_import_follows_the_lowered_method_into_its_companion() {
    let (primary, companions) = phorj::lift::lifter::lift_source_files(
        "<?php\nnamespace Rent\\Core;\nenum Tenure: string {\n    case LLI = 'LLI';\n    public static function safe(): string {\n        try { return \"s\"; } catch (\\RuntimeException $e) { return \"e\"; }\n    }\n}\n",
    )
    .expect("lifts");
    assert!(!primary.contains("ErrorModule"), "{primary}");
    let [(stem, fns)] = companions.as_slice() else {
        panic!("expected one companion, got {companions:?}");
    };
    assert_eq!(stem, "TenureFunctions");
    assert!(
        fns.contains("import Core.ErrorModule.RuntimeError;"),
        "{fns}"
    );
}

/// Row 4j (6C): a user exception class DECLARED in one file and thrown or caught in ANOTHER is the
/// project's own class — the directory lift seeds every file with the whole tree's class names, as it
/// does for enums — so the second draft carries no `// CANNOT LIFT … declare it` note about it.
#[test]
fn an_exception_class_declared_in_a_sibling_file_is_not_reported_unliftable() {
    let t = Tmp::new("xexc");
    t.write(
        "src/OopsException.php",
        "<?php\nnamespace App;\nfinal class OopsException extends \\RuntimeException {}\n",
    );
    t.write(
        "src/Guard.php",
        "<?php\nnamespace App;\nfinal class Guard { public function f(): string { try { throw new OopsException('x'); } catch (OopsException $e) { return 'c'; } } }\n",
    );
    t.write(
        "src/Stray.php",
        "<?php\nnamespace App;\nfinal class Stray { public function f(): string { try { return 'a'; } catch (NowhereException $e) { return 'c'; } } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    fn drafts(dir: &Path, acc: &mut Vec<(PathBuf, String)>) {
        for e in std::fs::read_dir(dir).expect("dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                drafts(&p, acc);
            } else if p.extension().is_some_and(|x| x == "phg") {
                acc.push((p.clone(), std::fs::read_to_string(&p).expect("draft")));
            }
        }
    }
    let mut all = Vec::new();
    drafts(&out.join("src"), &mut all);
    assert_eq!(all.len(), 3, "{all:?}");
    for (p, text) in &all {
        assert!(
            !text.contains("`OopsException` has no phorj counterpart"),
            "{}:\n{text}",
            p.display()
        );
    }
    // A class NOBODY declares is still reported — the seed widens `declared`, it does not mute the note.
    assert!(
        all.iter()
            .any(|(_, t)| t.contains("`NowhereException` has no phorj counterpart")),
        "{all:?}"
    );
}

/// Row 4j2(b), DEC-547: `throws` is decided over the WHOLE tree. `Classifier.classify` calls
/// `Parser::fold`, declared in another namespace, which throws a class `Classifier.php` never names —
/// so the lift must declare it on `classify`, spell the call `fold(…)?`, AND import the type the file
/// never `use`d. The project then loads and type-checks as one unit.
#[test]
fn a_throws_propagated_from_another_namespace_is_declared_and_imported() {
    let t = Tmp::new("xthrows");
    t.write(
        "composer.json",
        r#"{ "name": "acme/blog", "autoload": { "psr-4": { "Acme\\Blog\\": "src/" } } }"#,
    );
    t.write(
        "src/Errors/BadInputException.php",
        "<?php\nnamespace Acme\\Blog\\Errors;\nfinal class BadInputException extends \\RuntimeException {}\n",
    );
    t.write(
        "src/Errors/Parser.php",
        "<?php\nnamespace Acme\\Blog\\Errors;\nfinal class Parser { public static function fold(string $s): string { if ($s === '') { throw new BadInputException('empty'); } return $s; } }\n",
    );
    t.write(
        "src/Text/Classifier.php",
        "<?php\nnamespace Acme\\Blog\\Text;\nuse Acme\\Blog\\Errors\\Parser;\nfinal class Classifier { public function classify(string $s): string { return Parser::fold($s) . '!'; } }\n",
    );
    t.write(
        "src/index.php",
        "<?php\nnamespace Acme\\Blog;\nuse Acme\\Blog\\Text\\Classifier;\nuse Acme\\Blog\\Errors\\BadInputException;\n$c = new Classifier();\ntry { echo $c->classify('x'); } catch (BadInputException $e) { echo 'caught'; }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let classifier = read(&out.join("src/Acme/Blog/Text/Classifier.phg"));
    assert!(
        classifier.contains("classify(string s): string throws BadInputException"),
        "{classifier}"
    );
    assert!(classifier.contains("fold(s)?"), "{classifier}");
    assert!(
        classifier.contains("import Acme.Blog.Errors.BadInputException;"),
        "{classifier}"
    );
    let main = out.join("src/main.phg");
    let unit = phorj::loader::load(&main).expect("the lifted project loads");
    phorj::cli::check_and_expand(&unit.program, &unit.diag_src)
        .expect("the lifted project type-checks");
}

/// Row 4j2 (6C): the facts are keyed by LEAF name, so two `NotFoundException` classes in different
/// namespaces are indistinguishable to them. Rather than merge them — and import whichever file was
/// scanned last — an ambiguous leaf is dropped from the analysis and its sites stay loud.
#[test]
fn a_class_name_declared_in_two_namespaces_is_not_guessed() {
    let t = Tmp::new("xthrows_amb");
    t.write(
        "composer.json",
        r#"{ "name": "acme/blog", "autoload": { "psr-4": { "Acme\\Blog\\": "src/" } } }"#,
    );
    t.write(
        "src/A/NotFoundException.php",
        "<?php\nnamespace Acme\\Blog\\A;\nfinal class NotFoundException extends \\RuntimeException {}\n",
    );
    t.write(
        "src/B/NotFoundException.php",
        "<?php\nnamespace Acme\\Blog\\B;\nfinal class NotFoundException extends \\RuntimeException {}\n",
    );
    t.write(
        "src/A/Repo.php",
        "<?php\nnamespace Acme\\Blog\\A;\nfinal class Repo { public static function find(string $k): string { if ($k === '') { throw new NotFoundException('none'); } return $k; } }\n",
    );
    t.write(
        "src/C/Use.php",
        "<?php\nnamespace Acme\\Blog\\C;\nuse Acme\\Blog\\A\\Repo;\nfinal class Consumer { public function get(string $k): string { return Repo::find($k); } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let repo = read(&out.join("src/Acme/Blog/A/Repo.phg"));
    let consumer = read(&out.join("src/Acme/Blog/C/Use.phg"));
    assert!(!repo.contains("throws NotFoundException"), "{repo}");
    assert!(!consumer.contains("NotFoundException"), "{consumer}");
    assert!(!consumer.contains("find(k)?"), "{consumer}");
}

/// Row 4j2 (6C): a mapped `Core.ErrorModule` type can reach a file ONLY through propagation — no
/// `throw` or `catch` there names it — and the clause still needs its import.
#[test]
fn a_mapped_error_reaching_a_file_only_by_propagation_is_imported() {
    let t = Tmp::new("xthrows_mapped");
    t.write(
        "composer.json",
        r#"{ "name": "acme/blog", "autoload": { "psr-4": { "Acme\\Blog\\": "src/" } } }"#,
    );
    t.write(
        "src/Core/Guard.php",
        "<?php\nnamespace Acme\\Blog\\Core;\nfinal class Guard { public static function check(string $s): string { if ($s === '') { throw new \\InvalidArgumentException('empty'); } return $s; } }\n",
    );
    t.write(
        "src/Text/User.php",
        "<?php\nnamespace Acme\\Blog\\Text;\nuse Acme\\Blog\\Core\\Guard;\nfinal class User { public function run(string $s): string { return Guard::check($s); } }\n",
    );
    t.write(
        "src/index.php",
        "<?php\nnamespace Acme\\Blog;\nuse Acme\\Blog\\Text\\User;\n$u = new User();\ntry { echo $u->run('x'); } catch (\\InvalidArgumentException $e) { echo 'caught'; }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let user = read(&out.join("src/Acme/Blog/Text/User.phg"));
    assert!(
        user.contains("run(string s): string throws InvalidValueError"),
        "{user}"
    );
    assert!(
        user.contains("import Core.ErrorModule.InvalidValueError;"),
        "{user}"
    );
    let main = out.join("src/main.phg");
    let unit = phorj::loader::load(&main).expect("the lifted project loads");
    phorj::cli::check_and_expand(&unit.program, &unit.diag_src)
        .expect("the lifted project type-checks");
}

/// A tree beside the project holding one PHP class, and the project's own `src/In.php`.
fn project_with_a_neighbour(label: &str) -> Tmp {
    let t = Tmp::new(label);
    t.write("app/src/In.php", "<?php\nclass In {}\n");
    t.write("beside/Out.php", "<?php\nclass OutMarker {}\n");
    t
}

/// Lift `<t>/app`; the drafts it wrote (all text, concatenated) and its LIFT-REPORT.md.
fn lift_app(t: &Tmp) -> (String, String) {
    let out = t.path("out");
    lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts");
    let mut drafts = String::new();
    let mut dirs = vec![out.join("src")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).expect("read_dir") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                dirs.push(p);
            } else {
                drafts.push_str(&read(&p));
            }
        }
    }
    (drafts, read(&out.join("LIFT-REPORT.md")))
}

/// Every key of `composer.json` that holds a path, relative with `..` and absolute.
#[test]
fn a_composer_path_that_leads_out_of_the_project_is_reported_not_read() {
    for (key, absolute) in [
        ("psr-4", false),
        ("psr-4", true),
        ("classmap", false),
        ("classmap", true),
        ("files", true),
        ("bin", false),
    ] {
        let t = project_with_a_neighbour("outside");
        let target = if absolute {
            t.path("beside")
        } else {
            PathBuf::from("../beside")
        };
        let target = if matches!(key, "files" | "bin") {
            target.join("Out.php")
        } else {
            target
        };
        let target = target.to_string_lossy().replace('\\', "/");
        let json = match key {
            "psr-4" => format!(r#"{{"autoload":{{"psr-4":{{"A\\":"src/","B\\":"{target}"}}}}}}"#),
            "bin" => format!(r#"{{"autoload":{{"classmap":["src"]}},"bin":["{target}"]}}"#),
            _ => format!(r#"{{"autoload":{{"psr-4":{{"A\\":"src/"}},"{key}":["{target}"]}}}}"#),
        };
        t.write("app/composer.json", &json);
        let (drafts, report) = lift_app(&t);
        assert!(drafts.contains("class In"), "{key}: {drafts}");
        assert!(!drafts.contains("OutMarker"), "{key}: read it: {drafts}");
        assert!(report.contains("**1 of 2**"), "{key}: {report}");
        assert!(
            report.contains("leads outside the project directory"),
            "{key}: {report}"
        );
    }
}

/// A path with `..` that stays inside is an ordinary path, and names one directory once.
#[test]
fn a_composer_path_that_comes_back_into_the_project_is_lifted_once() {
    let t = project_with_a_neighbour("back_inside");
    t.write(
        "app/composer.json",
        r#"{"autoload":{"psr-4":{"A\\":"src/"},"classmap":["../app/src","lib/../src/In.php"]}}"#,
    );
    t.write("app/lib/Lib.php", "<?php\nclass Lib {}\n");
    let (drafts, report) = lift_app(&t);
    assert_eq!(drafts.matches("class In").count(), 1, "{drafts}");
    assert!(report.contains("**2 of 2**"), "{report}");
}

#[test]
#[cfg(unix)]
fn a_link_that_leads_out_of_the_project_is_reported_not_read() {
    use std::os::unix::fs::symlink;
    let t = project_with_a_neighbour("outside_link");
    symlink(t.path("beside/Out.php"), t.path("app/src/Linked.php")).expect("symlink");
    symlink(t.path("beside/Out.php"), t.path("app/tool")).expect("symlink");
    symlink("In.php", t.path("app/src/Same.php")).expect("symlink");
    // composer's own files are held to the same rule: this one would name every file of the neighbour.
    t.write(
        "beside/installed.json",
        r#"[{"name":"leak/ed","autoload":{"psr-4":{"X\\":"s"}}}]"#,
    );
    std::fs::create_dir_all(t.path("app/vendor/composer")).expect("mkdir");
    symlink(
        t.path("beside/installed.json"),
        t.path("app/vendor/composer/installed.json"),
    )
    .expect("symlink");
    t.write("app/src/Uses.php", "<?php\nuse X\\Y;\nclass Uses {}\n");
    let (drafts, report) = lift_app(&t);
    assert!(drafts.contains("class In"), "{drafts}");
    assert!(!drafts.contains("OutMarker"), "read it: {drafts}");
    assert!(report.contains("`src/Linked.php`"), "{report}");
    assert!(report.contains("`tool`"), "{report}");
    assert!(!report.contains("`src/Same.php`"), "{report}");
    let vendor = read(&t.path("out/VENDOR-REPORT.md"));
    assert!(
        vendor.contains("X\\Y") && !vendor.contains("leak/ed"),
        "{vendor}"
    );
}

/// Opening a pipe blocks until somebody writes to it: only regular files are opened.
#[test]
#[cfg(unix)]
fn a_pipe_in_the_tree_does_not_stop_the_lift() {
    let t = project_with_a_neighbour("pipe");
    std::fs::create_dir_all(t.path("app/vendor/composer")).expect("mkdir");
    let made = std::process::Command::new("mkfifo")
        .arg(t.path("app/src/pipe"))
        .arg(t.path("app/src/Pipe.php"))
        .arg(t.path("app/vendor/composer/installed.json"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let (drafts, report) = lift_app(&t);
    assert!(drafts.contains("class In"), "{drafts}");
    assert!(
        report.contains("`src/Pipe.php`") && report.contains("is not a regular file"),
        "{report}"
    );
}

/// What a lift does not read is in its report: a folder reached by a link, one too many levels down, and
/// a `composer.json` that is not the project's own or is no text.
#[test]
#[cfg(unix)]
fn what_a_lift_leaves_out_is_reported() {
    use std::os::unix::fs::symlink;
    let t = project_with_a_neighbour("left_out");
    symlink(t.path("beside"), t.path("app/src/shared")).expect("symlink");
    symlink(".", t.path("app/src/again")).expect("symlink");
    let deep = format!("app/src/{}", "d/".repeat(70));
    t.write(&format!("{deep}Deep.php"), "<?php\nclass Deep {}\n");
    let (drafts, report) = lift_app(&t);
    assert!(
        !drafts.contains("OutMarker") && !drafts.contains("class Deep"),
        "{drafts}"
    );
    assert!(report.contains("`src/shared`"), "{report}");
    assert!(!report.contains("`src/again`"), "{report}");
    assert!(report.contains("too many levels down"), "{report}");

    for (label, why) in [("link", "leads outside"), ("bytes", "is not UTF-8")] {
        let t = project_with_a_neighbour(&format!("composer_{label}"));
        let own = t.path("app/composer.json");
        if label == "link" {
            t.write("beside/composer.json", "{}");
            symlink(t.path("beside/composer.json"), &own).expect("symlink");
        } else {
            std::fs::write(&own, b"{\"name\": \"\xff\"}").expect("write");
        }
        let (_, report) = lift_app(&t);
        assert!(
            report.contains("`composer.json`") && report.contains(why),
            "{report}"
        );
    }
}

/// Two classes of one short name are two classes: what each declares never answers for the other.
#[test]
fn classes_of_one_name_in_two_namespaces_are_told_apart_or_noted() {
    let t = Tmp::new("two_points");
    t.write(
        "app/composer.json",
        r#"{"name":"acme/app","autoload":{"psr-4":{"App\\":"src/"}}}"#,
    );
    let point = |ns: &str, v: &str, on: &str| {
        format!(
            "<?php\nnamespace App\\{ns};\nfinal class Point {{\n  public function __construct(public {v} $v, public {on} $on) {{}}\n}}\n"
        )
    };
    t.write("app/src/A/Point.php", &point("A", "float", "bool"));
    t.write("app/src/B/Point.php", &point("B", "string", "int"));
    t.write(
        "app/src/C/Show.php",
        "<?php\nnamespace App\\C;\nuse App\\A\\Point;\nfinal class Show {\n  public function text(Point $p): string { return \"v=\" . $p->v . \" on=\" . $p->on; }\n}\n",
    );
    let error = |ns: &str, base: &str| {
        format!("<?php\nnamespace App\\{ns};\nclass AppException extends \\{base} {{}}\n")
    };
    t.write("app/src/A/AppException.php", &error("A", "Exception"));
    t.write(
        "app/src/B/AppException.php",
        &error("B", "RuntimeException"),
    );
    t.write(
        "app/src/C/Run.php",
        "<?php\nnamespace App\\C;\nuse App\\A\\AppException;\nfinal class Run {\n  public function go(int $n): string {\n    try {\n      if ($n > 0) { throw new AppException(\"boom\"); }\n      return \"ok\";\n    } catch (\\RuntimeException $e) { return \"runtime\"; }\n    catch (\\Exception $e) { return \"other\"; }\n  }\n}\n",
    );
    lift_app(&t);
    let draft = |name: &str| {
        let mut all = Vec::new();
        find_drafts(&t.path("out"), name, &mut all);
        assert_eq!(all.len(), 1, "{name}: {all:?}");
        read(&all[0])
    };
    let show = draft("Show.phg");
    assert!(show.contains("verify"), "{show}");
    let run = draft("Run.phg");
    assert!(
        run.contains("CANNOT LIFT: a thrown `AppException` reaches `catch (Exception)` in PHP"),
        "{run}"
    );
}

fn find_drafts(dir: &Path, name: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_drafts(&path, name, out);
        } else if path.file_name().is_some_and(|n| n == name) {
            out.push(path);
        }
    }
}

/// DEC-737: a case and a class of one namespace share no name, whichever files they are in; the same name in
/// another namespace is free. A result a sibling file returns is dropped by name.
#[test]
fn a_file_is_lifted_knowing_its_siblings() {
    let t = Tmp::new("siblings");
    t.write(
        "composer.json",
        r#"{ "name": "acme/blog", "autoload": { "psr-4": { "Acme\\Blog\\": "src/" } } }"#,
    );
    let enum_in = |ns: &str| {
        format!("<?php\nnamespace Acme\\Blog\\{ns};\nenum Kind {{ case Post; case Page; }}\n")
    };
    t.write("src/A/Kind.php", &enum_in("A"));
    t.write("src/B/Kind.php", &enum_in("B"));
    t.write(
        "src/A/Post.php",
        "<?php\nnamespace Acme\\Blog\\A;\nfinal class Post { public function save(): bool { return true; } }\n",
    );
    t.write(
        "src/B/Use.php",
        "<?php\nnamespace Acme\\Blog\\B;\nuse Acme\\Blog\\A\\Post;\nfinal class Saver { public function run(Post $p): void { $p->save(); } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(report.contains("has a case `Post`"), "{report}");
    assert!(!out.join("src/Acme/Blog/A/Kind.phg").exists());
    assert!(out.join("src/Acme/Blog/B/Kind.phg").exists());
    let user = read(&out.join("src/Acme/Blog/B/Use.phg"));
    assert!(user.contains("discard p.save();"), "{user}");
}

/// `str_contains($h, …)` is `h.contains(…)` in a draft, which would call the function `contains` of a sibling file.
#[test]
fn a_function_of_a_sibling_does_not_answer_a_call_of_phorjs_own() {
    let t = Tmp::new("sibling_function");
    t.write(
        "composer.json",
        r#"{ "name": "acme/blog", "autoload": { "psr-4": { "Acme\\Blog\\": "src/" } } }"#,
    );
    let file = |ns: &str, body: &str| format!("<?php\nnamespace Acme\\Blog\\{ns};\n{body}\n");
    t.write(
        "src/A/functions.php",
        &file(
            "A",
            "function contains(string $h, string $n): bool { return false; }",
        ),
    );
    let user = "final class Finder { public function has(string $h): bool { return str_contains($h, 'b'); } }";
    t.write("src/A/Finder.php", &file("A", user));
    t.write("src/B/Finder.php", &file("B", user));
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let beside = read(&out.join("src/Acme/Blog/A/Finder.phg"));
    assert!(beside.contains("String.contains(h, \"b\")"), "{beside}");
    let elsewhere = read(&out.join("src/Acme/Blog/B/Finder.phg"));
    assert!(elsewhere.contains("h.contains(\"b\")"), "{elsewhere}");
}

/// The file with the program's own statements becomes `package Main`, where the files without a namespace are.
#[test]
fn the_entry_file_does_not_find_a_function_of_a_file_without_a_namespace() {
    let t = Tmp::new("entry_function");
    let length = "/** @param list<int> $xs */\nfunction length(array $xs): int { return -1; }\n";
    t.write("helpers.php", &format!("<?php\n{length}"));
    let body = "$xs = [1, 2];\necho count($xs);\n";
    t.write("index.php", &format!("<?php\nnamespace App;\n{body}"));
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let entry = read(&out.join("src/main.phg"));
    assert!(entry.contains("List.length(xs)"), "{entry}");

    let t = Tmp::new("entry_function_back");
    t.write(
        "helpers.php",
        "<?php\n/** @param list<int> $xs */\nfunction size(array $xs): int { return count($xs); }\n",
    );
    t.write(
        "index.php",
        &format!("<?php\nnamespace App;\n{length}{body}"),
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let helpers = read(&out.join("src/helpers.phg"));
    assert!(helpers.contains("List.length(xs)"), "{helpers}");
}

/// The same for the method of an enum, which becomes a function: `strrev(…)` of the one file would be the other's.
#[test]
fn the_entry_file_does_not_find_an_enums_method_of_a_file_without_a_namespace() {
    let own =
        "enum S { case A; public static function strrev(string $s): string { return \"own\"; } }\n";
    let call = "echo strrev(\"ab\");\n";
    let user = "function back(string $s): string { return strrev($s); }\n";
    for (helper, entry, bad) in [
        (
            own.to_string(),
            format!("namespace App;\n{call}"),
            "index.php",
        ),
        (
            user.to_string(),
            format!("namespace App;\n{own}echo 1;\n"),
            "helper.php",
        ),
        (
            format!("namespace Lib;\n{own}"),
            format!("namespace App;\n{call}"),
            "",
        ),
    ] {
        let t = Tmp::new("entry_enum");
        t.write("helper.php", &format!("<?php\n{helper}"));
        t.write("index.php", &format!("<?php\n{entry}"));
        let out = t.path("out");
        let lifted = lift_directory(&t.0, &out, VendorMode::Report);
        let report = read(&out.join("LIFT-REPORT.md"));
        let refused =
            report.contains("method of an enum") || report.contains("one meaning for a name");
        assert_eq!(refused, !bad.is_empty(), "{bad}: {report} {lifted:?}");
        assert!(bad.is_empty() || report.contains(bad), "{bad}: {report}");
    }
}

/// The entry file lands in `package Main`, so a file there finds its functions, which PHP does not.
#[test]
fn a_file_without_a_namespace_does_not_find_the_entrys_own_function() {
    let t = Tmp::new("entry_own");
    let back = "<?php\nfunction back(string $s): string { return strrev($s); }\n";
    t.write("helper.php", back);
    t.write(
        "index.php",
        "<?php\nnamespace App;\nfunction strrev(string $s): string { return \"own\"; }\necho back(\"ab\");\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(report.contains("Lifted **1 of 2**"), "{report}");
    assert!(report.contains("PHP's own function"), "{report}");
}

/// The method of an enum of another namespace is a function of another package: a call of it must not find one here.
#[test]
fn a_call_of_an_enums_method_does_not_find_a_function_of_its_own_file() {
    let count = |name: &str, own: &str, call: &str| {
        let t = Tmp::new(name);
        t.write(
            "S.php",
            "<?php\nnamespace App;\nenum S { case A;\n\
             public static function area(float $x): string { return \"enum\"; }\n\
             public function label(): string { return \"enum\"; } }\n",
        );
        let index = format!("<?php\nnamespace Web;\nuse App\\S;\n{own}\necho {call};\n");
        t.write("index.php", &index);
        let out = t.path("out");
        lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
        let report = read(&out.join("LIFT-REPORT.md"));
        let refused = report.contains("becomes a function of another package");
        assert_eq!(!refused, report.contains("Lifted **2 of 2**"), "{report}");
        refused
    };
    let area = "function area(float $x): string { return \"own\"; }";
    let label = "function label(S $s): string { return \"<\" . $s->label() . \">\"; }";
    let class = "final class P { public function label(): string { return \"p\"; } }\n\
                 function label(P $p): string { return $p->label(); }";
    assert!(count("far_static", area, "S::area(1.0)"));
    assert!(count("far_value", label, "label(S::A)"));
    assert!(!count("far_alone", "", "S::area(1.0)"));
    assert!(!count("far_class", class, "label(new P())"));
    let text = "function area(string $x): string { return \"own\"; }";
    assert!(!count("far_other", text, "S::area(1.0)"));
}

/// Which enum a call names is read as PHP reads it, and where its function lands is not where its namespace says for
/// the entry file, which becomes `package Main`.
#[test]
fn a_call_of_an_enums_method_is_judged_by_the_enum_it_names() {
    let lift = |name: &str, files: &[(&str, &str)]| {
        let t = Tmp::new(name);
        t.write(
            "S.php",
            "<?php\nnamespace App;\nenum S { case A;\n\
             public static function area(float $x): string { return \"enum\"; }\n\
             public function label(): string { return \"enum\"; } }\n",
        );
        for (file, body) in files {
            t.write(file, &format!("<?php\n{body}\n"));
        }
        let out = t.path("out");
        lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
        let report = read(&out.join("LIFT-REPORT.md"));
        let all = files.len() + 1;
        let refused = report.contains("becomes a function of another package");
        let whole = report.contains(&format!("Lifted **{all} of {all}**"));
        assert_eq!(!refused, whole, "{name}: {report}");
        (refused, out.join("src"), t)
    };
    let own = "function area(float $x): string { return \"own\"; }";
    let refused = |name: &str, files: &[(&str, &str)]| assert!(lift(name, files).0, "{name}");
    let aliased = format!("namespace Web;\nuse App\\S as T;\n{own}\necho T::area(1.0);");
    refused("by_alias", &[("index.php", &aliased)]);
    let rooted = format!("namespace Web;\n{own}\necho \\App\\S::area(1.0);");
    refused("by_path", &[("index.php", &rooted)]);
    // The entry leaves `App` for `Main`, where the function of `helpers.php` is.
    let entry = ("index.php", "namespace App;\necho S::area(1.0);");
    refused("entry_leaves", &[("helpers.php", own), entry]);
    let lib = "namespace Lib;\nenum S { case A;\n\
               public static function area(float $x): string { return \"lib\"; } }";
    let other = "namespace App;\nuse Lib\\S as L;\n\
                 function w(): string { return L::area(1.0); }";
    refused("one_name", &[("L.php", lib), ("W.php", other)]);

    // Each call means the enum of its own namespace, and no function takes the values of both.
    let lib = "namespace Lib;\nenum S { case A;\n\
               public static function area(float $x): string { return \"lib\"; }\n\
               public function label(): string { return \"lib\"; } }";
    let near = "namespace Lib;\nfunction w(S $s): string { return S::area(1.0) . $s->label(); }";
    assert!(!lift("two_apart", &[("L.php", lib), ("W.php", near)]).0);

    let made = "namespace Web;\nuse App\\S;\n\
                final class P { public function label(): string { return \"p\"; } }\n\
                function label(S $s): string { return \"own\"; }\n\
                function go(): string { return (new P())->label(); }";
    assert!(!lift("made_here", &[("P.php", made)]).0);
    // `Web\S` is a class, though `App\S` is an enum.
    let class = "namespace Web;\n\
                 final class S { const A = 1;\n\
                 public static function area(float $x): string { return \"class\"; } }";
    let calls = format!("namespace Web;\n{own}\necho S::area(1.0), S::A;");
    let (refused, src, _t) = lift(
        "class_of_its_name",
        &[("K.php", class), ("index.php", &calls)],
    );
    assert!(!refused);
    let main = read(&src.join("main.phg"));
    assert!(
        main.contains("S.area(1.0)") || main.contains("S::area(1.0)"),
        "{main}"
    );
    assert!(!main.contains("new S"), "{main}");
    let alone = ("index.php", "namespace App;\necho S::area(1.0);");
    assert!(!lift("entry_alone", &[alone]).0);
}

/// `\S` in a namespace is the `S` without one.
#[test]
fn a_class_named_from_the_root_is_the_one_without_a_namespace() {
    let t = Tmp::new("from_root");
    t.write(
        "S.php",
        "<?php\nenum S { case A;\npublic static function area(float $x): string { return \"enum\"; } }\n\
         class Base { public function hi(): string { return \"b\"; } }\n",
    );
    t.write(
        "A.php",
        "<?php\nnamespace App;\nfinal class A extends \\Base {\n\
         public function hi(): string { return \\Base::hi() . \\S::area(1.0); }\n\
         public function s(): \\S { return \\S::A; } }\n",
    );
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let draft = read(&out.join("src/App/A.phg"));
    for part in ["parent(Base).hi()", "{area(1.0)}", "new S.A()"] {
        assert!(draft.contains(part), "{part}: {draft}");
    }
}

/// The methods of two enums become functions of one package: `S::area(1)` would be `area(1)`, which `T`'s takes too.
#[test]
fn methods_of_two_enums_that_could_take_one_call_are_refused() {
    let t = Tmp::new("two_enums");
    let file = |name: &str, param: &str| {
        format!(
            "<?php\nnamespace App;\nenum {name} {{ case A;\n\
             public static function area({param} $x): string {{ return \"{name}\"; }} }}\n"
        )
    };
    t.write("S.php", &file("S", "float"));
    t.write("T.php", &file("T", "int"));
    let label = |name: &str| {
        format!(
            "<?php\nnamespace Other;\nenum {name} {{ case A;\n\
             public function label(): string {{ return \"{name}\"; }} }}\n"
        )
    };
    t.write("U.php", &label("U"));
    t.write("V.php", &label("V"));
    let out = t.path("out");
    lift_directory(&t.0, &out, VendorMode::Report).expect("the directory lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert!(report.contains("Lifted **2 of 4**"), "{report}");
    assert!(
        report.contains("beside another function `area`"),
        "{report}"
    );
}

/// Text that looks like an entry inside a string makes no entry of a class file.
#[test]
fn an_entry_attribute_inside_a_string_is_no_entry() {
    let t = Tmp::new("entry_text");
    t.write("app/src/Doc.php", "<?php\nnamespace App;\nclass Doc { public function t(): string { return '#[Entry(kind)]'; } }\n");
    let out = t.path("out");
    lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts");
    assert!(!out.join("src/main.phg").exists());
    assert!(read(&out.join("src/App/Doc.phg")).contains("package App;"));
}

/// Two files whose names differ by case only would be one file on Windows and macOS.
#[test]
fn drafts_whose_names_differ_by_case_only_do_not_share_a_file_name() {
    let t = Tmp::new("case_names");
    t.write(
        "app/src/a/Money.php",
        "<?php\nnamespace App;\nclass Money {}\n",
    );
    t.write(
        "app/src/b/money.php",
        "<?php\nnamespace App;\nclass Coin {}\n",
    );
    let out = t.path("out");
    lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts");
    let mut names: Vec<String> = std::fs::read_dir(out.join("src/App"))
        .expect("package dir")
        .map(|e| {
            e.expect("entry")
                .file_name()
                .to_string_lossy()
                .to_lowercase()
        })
        .collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 2, "{names:?}");
}

/// A file that is not text is named as unread, not called a bootstrap file.
#[test]
fn a_file_outside_the_autoload_map_that_is_not_text_is_a_failure() {
    let t = Tmp::new("not_text");
    t.write(
        "app/composer.json",
        "{\"autoload\": {\"psr-4\": {\"App\\\\\": \"src/\"}}}",
    );
    t.write("app/src/A.php", "<?php\nnamespace App;\nclass A {}\n");
    let odd = t.write("app/tools/odd.php", "");
    std::fs::write(&odd, b"<?php\n// \xff\xfe\nclass Odd {}\n").expect("write");
    let out = t.path("out");
    lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("LIFT-REPORT.md"));
    let line = report
        .lines()
        .find(|l| l.contains("odd.php"))
        .unwrap_or_default();
    assert!(line.contains("UTF-8"), "{report}");
}

/// A file the parser refuses still names every package of its `use` lines.
#[test]
fn grouped_and_listed_uses_of_a_refused_file_are_all_reported() {
    let t = Tmp::new("uses");
    t.write("app/src/A.php", "<?php\nnamespace App;\nclass A {}\n");
    t.write(
        "app/src/B.php",
        "<?php\nnamespace App;\nuse Acme\\Log\\{Reader, Sub\\Writer as W};\nuse Other\\One, Other\\Two as T;\n\
         class B { function f(int &$x): void {} }\n",
    );
    let out = t.path("out");
    lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts");
    let report = read(&out.join("VENDOR-REPORT.md"));
    for name in [
        "Acme\\Log\\Reader",
        "Acme\\Log\\Sub\\Writer",
        "Other\\One",
        "Other\\Two",
    ] {
        assert!(report.contains(name), "{name}: {report}");
    }
}

/// The entry's draft goes to `src/main.phg`: a `main.php` that only declares classes is not lost under it.
#[test]
fn the_entry_never_overwrites_another_draft() {
    for name in ["main.php", "Main.php"] {
        let t = Tmp::new("main_twice");
        t.write(
            &format!("app/src/{name}"),
            "<?php\nclass Kept { public function n(): int { return 1; } }\n",
        );
        t.write("app/src/run.php", "<?php\necho 1;\n");
        let out = t.path("out");
        lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts");
        assert!(read(&out.join("src/main.phg")).contains("#[Entry("));
        let drafts: Vec<String> = std::fs::read_dir(out.join("src"))
            .expect("src")
            .map(|e| read(&e.expect("entry").path()))
            .collect();
        assert_eq!(drafts.len(), 2);
        assert!(drafts.iter().any(|d| d.contains("class Kept")));
        phorj::loader::load(&out.join("src/main.phg")).expect("the lifted project loads");
    }
}

/// With nothing to lift there is no report, so the message names the file that could not be read.
#[test]
fn an_unreadable_file_is_named_when_nothing_is_lifted() {
    let t = Tmp::new("only_unread");
    t.write("app/src/.gitkeep", "");
    t.write(
        "app/public/index.php",
        "<?php\nreturn function () { return 1; };\n",
    );
    let odd = t.write("app/tools/odd.php", "");
    std::fs::write(&odd, b"<?php\n// \xff\xfe\nclass Odd {}\n").expect("write");
    t.write(
        "app/composer.json",
        "{\"autoload\": {\"psr-4\": {\"App\\\\\": \"src/\"}}}",
    );
    let why = lift_directory(&t.path("app"), &t.path("out"), VendorMode::Report).err();
    let why = format!("{why:?}");
    assert!(why.contains("odd.php") && why.contains("UTF-8"), "{why}");
}

/// What the other files of the namespace declare counts too, for a name that is not imported.
#[test]
fn a_path_from_the_root_beside_a_class_of_the_namespace() {
    let t = Tmp::new("two_meanings");
    let class = |ns: &str, v: i32| {
        format!("<?php\n{ns}class Money {{ public static function of(): int {{ return {v}; }} }}\n")
    };
    let user = |name: &str, body: &str| {
        format!("<?php\nnamespace App;\nclass {name} {{ public function n(): int {{ return {body}; }} }}\n")
    };
    t.write("app/src/Money.php", &class("namespace App;\n", 1));
    t.write("app/src/Lib/Money.php", &class("namespace App\\Lib;\n", 10));
    t.write(
        "app/src/total.php",
        "<?php\nnamespace App;\nfunction total(): int { return 1; }\n",
    );
    // Its import says which one, so it lifts.
    t.write("app/src/Sum.php", &user("Sum", "\\App\\Lib\\Money::of()"));
    // Nothing imports a global name: the draft would find the one of the package.
    t.write("app/src/Root.php", &user("Root", "\\Money::of()"));
    t.write("app/src/Call.php", &user("Call", "\\total()"));
    let out = t.path("out");
    lift_directory(&t.path("app"), &out, VendorMode::Report).expect("lifts the rest");
    let report = read(&out.join("LIFT-REPORT.md"));
    assert_eq!(
        report.matches("one meaning for a name").count(),
        2,
        "{report}"
    );
    let sum = read(&out.join("src/App/Sum.phg"));
    assert!(sum.contains("import App.Lib.Money;"), "{sum}");
}
