//! DEC-357 (CAPTURE-WRITE-UNREJECTED): a lambda captures its enclosing locals by value, so writing
//! a captured local inside the lambda changes only the copy and the write is lost on every leg. The
//! checker refuses it (`E-CAPTURE-WRITE`). A captured object's field, the lambda's own parameters and
//! locals stay assignable, and `Core.Mutable` (DEC-368) is the box to capture for shared state.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.List;
";

fn program(body: &str) -> String {
    format!("{HEAD}{body}")
}

fn refused(body: &str) {
    let err = cmd_check(&program(body)).expect_err("the program must be refused");
    assert!(
        err.contains("E-CAPTURE-WRITE"),
        "expected E-CAPTURE-WRITE: {err}"
    );
    assert!(
        err.contains("Mutable<T>"),
        "the hint names Mutable<T>: {err}"
    );
}

fn accepted(body: &str) {
    if let Err(e) = cmd_check(&program(body)) {
        panic!("the program must check clean: {e}");
    }
}

fn main_with(stmts: &str) -> String {
    format!("#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{stmts}\n}}\n")
}

#[test]
fn assigning_a_captured_local_is_refused() {
    refused(&main_with(
        "  mutable int n = 0;
  var inc = function(): void { n = n + 1; };
  inc();
  Output.printLine(\"{n}\");",
    ));
}

#[test]
fn the_ruled_list_map_accumulator_is_refused() {
    refused(&main_with(
        "  mutable int total = 0;
  List<int> nums = [1, 2, 3];
  discard List.map(nums, function(int x): int { total = total + x; return x; });
  Output.printLine(\"total={total}\");",
    ));
}

#[test]
fn a_compound_assignment_to_a_capture_is_refused() {
    refused(&main_with(
        "  mutable int n = 0;
  var inc = function(): void { n += 2; };
  inc();",
    ));
}

#[test]
fn an_element_of_a_capture_is_not_written() {
    refused(&main_with(
        "  mutable List<int> xs = [1, 2]; var f = function(): void { xs[0] = 9; }; f();",
    ));
    refused(&main_with(
        "  mutable List<int> xs = [1, 2]; var f = function(): void { xs[0] += 9; }; f();",
    ));
    refused(&main_with(
        "  mutable Map<string, List<int>> m = [\"a\" => [1]]; var f = function(): void { m[\"a\"][0] = 9; }; f();",
    ));
    refused(&main_with(
        "  mutable (a: int, b: int) t = (a: 1, b: 2); var f = function(): void { t.a = 9; }; f();",
    ));
    // Its own list, and one an object holds.
    accepted(&main_with(
        "  var f = function(): int { mutable List<int> ys = [1]; ys[0] = 9; return ys[0]; };
  Output.printLine(\"{f()}\");",
    ));
}

#[test]
fn a_write_nested_in_a_loop_or_branch_is_refused() {
    refused(&main_with(
        "  mutable int n = 0;
  var f = function(int k): void { for (int i in [1, 2]) { if (i == k) { n = i; } } };
  f(1);",
    ));
    refused(&main_with(
        "  mutable int n = 0;
  var f = function(int k): void { mutable int i = 0; while (i < k) { i = i + 1; n = i; } };
  f(1);",
    ));
}

#[test]
fn narrowing_a_capture_inside_the_lambda_does_not_hide_it() {
    refused(&main_with(
        "  mutable int? n = 0;
  var f = function(): void { if (n is int) { n = n + 1; } };
  f();",
    ));
}

#[test]
fn an_inner_lambda_may_not_write_an_outer_lambda_local() {
    refused(&main_with(
        "  var outer = function(): void {
    mutable int m = 0;
    var inner = function(): void { m = 1; };
    inner();
  };
  outer();",
    ));
}

#[test]
fn a_lambda_may_assign_its_own_params_and_locals() {
    accepted(&main_with(
        "  var f = function(int x): int { mutable int y = x; y = y + 1; return y; };
  Output.printLine(\"{f(1)}\");",
    ));
}

#[test]
fn a_lambda_local_shadowing_an_outer_one_stays_assignable_when_narrowed() {
    // The guard narrowing replaces the lambda's own `y` in place; it must not read as the outer `y`.
    accepted(&main_with(
        "  int? y = 1;
  var f = function(): void { mutable int? y = null; if (y is null) { return; } y = 2; };
  f();
  var g = function(): void { mutable int? y = null; y = 3; };
  g();",
    ));
}

#[test]
fn a_captured_objects_field_stays_assignable() {
    accepted(&format!(
        "class Box {{ constructor(public mutable int n) {{}} }}\n{}",
        main_with(
            "  Box b = new Box(0);
  var inc = function(): void { b.n = b.n + 1; };
  inc();
  Output.printLine(\"{b.n}\");",
        )
    ));
}

#[test]
fn an_ordinary_function_assigns_its_locals_as_before() {
    accepted(&main_with(
        "  mutable int n = 0;
  n = n + 1;
  Output.printLine(\"{n}\");",
    ));
}

#[test]
fn a_captured_mutable_box_shares_its_value_on_every_leg() {
    let src = program(&format!(
        "import Core.Mutable;
function bump(Mutable<int> n): void {{ n.value = n.value + 1; }}
{}",
        main_with(
            "  Mutable<int> hits = new Mutable(0);
  bump(hits);
  List<int> nums = [1, 2, 3];
  discard List.map(nums, function(int x): int { hits.value = hits.value + x; return x; });
  Output.printLine(\"hits={hits.value}\");",
        )
    ));
    let expected = "hits=7\n";
    assert_eq!(cmd_treewalk(&src).unwrap(), expected, "interpreter");
    assert_eq!(cmd_run(&src).unwrap(), expected, "VM");
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let have_php = std::env::var("PHORJ_SKIP_PHP").as_deref() != Ok("1")
        && std::process::Command::new(&php)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
    if !have_php {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        return;
    }
    let dir = std::env::temp_dir().join(format!("phorj-capture-write-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let php_file = dir.join("prog.php");
    std::fs::write(&php_file, cmd_transpile(&src).expect("transpiles")).unwrap();
    let out = std::process::Command::new(&php)
        .arg(&php_file)
        .output()
        .expect("php runs");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected,
        "php; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mutable_is_not_in_the_wind() {
    let err = cmd_check(&program(&main_with(
        "  Mutable<int> hits = new Mutable(0);
  Output.printLine(\"{hits.value}\");",
    )))
    .expect_err("Mutable needs its import");
    assert!(
        err.contains("E-UNKNOWN-TYPE") || err.contains("E-INJECTED-TYPE-BARE"),
        "{err}"
    );
}
