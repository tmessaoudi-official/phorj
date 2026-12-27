//! The names a file gives to the types and functions of other packages.

use super::{agrees, entry};

/// A library's function import does not take the name from the program's variables.
#[test]
fn a_function_import_of_another_file_shadows_nothing_here() {
    agrees(
        &entry(
            "import Acme.Lib.week;",
            "function twice(int day): int { return day * 2; }",
            r#"int day = 3; Output.printLine("{week()} {day} {twice(day)}");"#,
        ),
        &[
            ("Acme/More/day.phg", "package Acme.More;\nfunction day(): int { return 1; }"),
            ("Acme/Lib/week.phg", "package Acme.Lib;\nimport Acme.More.day;\nfunction week(): int { return day() * 7; }"),
        ],
        "7 3 6\n",
    );
}

const BOX: (&str, &str) = (
    "Acme/Lib/Box.phg",
    "package Acme.Lib;
class Box { public static int made = 4; public static int seed = Box.base() + 1;
constructor(public int n) {} public static function base(): int { return 8; } }",
);

/// A type of another package is named wherever a type can be: a field or static initializer, a type
/// argument, a match pattern.
#[test]
fn a_type_of_another_package_is_named_in_every_position() {
    agrees(
        &entry(
            "import Acme.Lib.Box;",
            "class Holder { public Box own = new Box(3); public static int y = Box.made; public static Box kept = new Box(6); }
function id<T>(T x): T { return x; }
function kind(Box | int x): string { return match (x) { Box b => \"box {b.n}\", int i => \"int {i}\", }; }",
            r#"Holder h = new Holder(); Output.printLine("{h.own.n} {Holder.y} {Holder.kept.n} {Box.seed}"); Output.printLine("{id<Box>(new Box(7)).n} {kind(new Box(5))} {kind(2)}");"#,
        ),
        &[BOX],
        "3 4 6 9\n7 box 5 int 2\n",
    );
}

/// PHP needs the class name the program is emitted with, which for these is not the one phorj writes.
#[test]
fn a_library_uses_a_library_type_php_names_otherwise() {
    agrees(
        &entry(
            "import Core.Decimal.RoundingMode; import Acme.Lib.kind;",
            "",
            r#"Output.printLine("{kind(new RoundingMode.HalfUp())} {kind(new RoundingMode.Up())}");"#,
        ),
        &[(
            "Acme/Lib/kind.phg",
            "package Acme.Lib;\nimport Core.Decimal.RoundingMode;\nfunction kind(RoundingMode m): int { return match (m) { RoundingMode.HalfUp() => 1, default => 3, }; }",
        )],
        "1 3\n",
    );
}
