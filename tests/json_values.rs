//! A `Json` value is the same one however it was made: by its constructor, or read from a text and not opened yet.
//! Every case is matched, compared, dumped, reflected, passed on and written, on every leg.

mod legs;

use legs::every_leg;

#[test]
fn a_built_value_and_a_read_one_are_the_same_on_every_leg() {
    let got = every_leg("json-values", include_str!("fixtures/json_values.phg"));
    assert_eq!(got, include_str!("fixtures/json_values.out"));
}

#[test]
fn the_class_name_of_a_value_is_its_case_read_or_built() {
    let src = r#"package Main;
import Core.Output;
import Core.Json;
import Core.Result;
import Core.Reflection;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Json j = match (Json.parse("[1, [2], \{\}]")) { Result.Success(v) => v, Result.Failure(_) => new Json.Null() };
    Output.printLine(Reflection.className(j) ?? "none");
    List<Json> xs = match (j) { Json.Array(held) => held, default => new List<Json>() };
    for (Json x in xs) { Output.printLine(Reflection.className(x) ?? "none"); }
    Output.printLine(Reflection.className(new Json.Array(new List<Json>())) ?? "none");
}
"#;
    assert_eq!(
        every_leg("json-class-names", src),
        "Array\nInt\nArray\nObject\nArray\n"
    );
}

/// The library's enum is not in the program, so `Json` is an enum like any other, whatever its shape.
#[test]
fn a_json_enum_of_the_program_is_its_own() {
    let src = r#"package Main;
import Core.Output;
import Core.DebugModule;
import Core.DebugModule.Debug;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
enum Json { Null(), Bool(bool value), Int(int value), Float(float value), String(string value),
    Array(List<Json> items), Object(Map<string, Json> entries) }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Json j = new Json.Array([new Json.Int(1), new Json.Null(), new Json.Object(["k" => new Json.Bool(true)])]);
    discard Debug.dump(j);
    Output.printLine(match (j) { Json.Array(xs) => if (xs[0] == new Json.Int(1)) { "one" } else { "other" }, default => "?" });
}
"#;
    assert_eq!(
        every_leg("json-own-enum", src),
        concat!(
            "Json.Array([\n        Json.Int(1)\n        Json.Null\n",
            "        Json.Object({ \"k\" => Json.Bool(true) })\n    ])\none\n"
        )
    );
}

/// Two documents cut off after every byte, and with every byte changed to each of eighteen others: what each is read as,
/// or the place and the reason of the refusal.
#[test]
fn a_broken_document_is_refused_the_same_way_on_every_leg() {
    let got = every_leg("json-broken", include_str!("fixtures/json_broken.phg"));
    let refused = |reason: &str| got.matches(reason).count();
    assert_eq!(
        (got.lines().count(), refused(": failed: byte ")),
        (4004, 3757)
    );
    // One count for each reason, so that a refusal that changes its reason is seen.
    let reasons = [
        "unexpected end of input",
        "expected `,` or `]`",
        "expected `,` or `}`",
        "expected a value",
        "expected a string key",
        "expected a digit",
        "expected `:`",
        "invalid `\\u` escape",
        "invalid escape",
        "control character in a string",
        "unexpected text after the value",
    ];
    assert_eq!(
        reasons.map(refused),
        [1420, 745, 87, 648, 153, 133, 100, 264, 49, 110, 48]
    );
    // Every place, and what is read where nothing is refused: FNV-1a of the answers of the engine before the level
    // was built while the text is checked.
    let sum = got.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
        (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    });
    assert_eq!((got.len(), sum), (168_463, 0x0426_fddf_859f_6512));
}
