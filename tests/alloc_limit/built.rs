//! What a program builds without naming a size: literals, objects, closures, texts a library function
//! makes on the way, output that is caught. And programs that fit, which must not be refused.

use super::{refuses_at, run_limited, run_limited_with, LIMIT_KIB, SMALL_KIB};

/// A statement `round` repeated until the memory is used up, with what it needs before the loop. The
/// `rest` stands beside `main` and leaves its last brace open for the closing brace of the program.
struct Built<'a> {
    tag: &'static str,
    imports: &'static [&'static str],
    before: &'a str,
    round: String,
    rest: &'static str,
}

const LIST: &[&str] = &["Core.List"];

fn numbers(n: usize) -> String {
    format!("[{}]", vec!["i"; n].join(", "))
}

fn check(b: &Built) {
    let rest = if b.rest.is_empty() {
        String::new()
    } else {
        format!("\n}}\n{}", b.rest)
    };
    let body = format!(
        "{}\nfor (int i in 0..1000000000) {{ {} }}{rest}",
        b.before, b.round
    );
    refuses_at(SMALL_KIB, b.tag, b.imports, &body);
}

fn literal(tag: &'static str, of: &str, value: &str) {
    let before = format!("mutable List<{of}> all = new List<{of}>();");
    check(&Built {
        tag,
        imports: LIST,
        before: &before,
        round: format!("all = List.append(all, {value});"),
        rest: "",
    });
}

#[test]
fn long_list_literals_past_the_limit_are_refused() {
    literal("built-list", "List<int>", &numbers(700));
}

#[test]
fn nested_list_literals_past_the_limit_are_refused() {
    let row = format!("[{}]", vec![numbers(60); 10].join(", "));
    literal("built-rows", "List<List<int>>", &row);
}

#[test]
fn map_literals_past_the_limit_are_refused() {
    let pairs: Vec<String> = (0..400).map(|k| format!("{k} => i")).collect();
    literal(
        "built-map",
        "Map<int, int>",
        &format!("[{}]", pairs.join(", ")),
    );
}

/// Rows of short texts. The allocator takes them from blocks of 64 MB, and what it does without a next block
/// depends on where the limit falls in one.
#[test]
fn short_texts_past_the_limit_are_refused() {
    let row: Vec<String> = (0..16)
        .map(|c| format!("\"some column number {c} of row {{i}}\""))
        .collect();
    let round = format!("all = List.append(all, [{}]);", row.join(", "));
    let body = format!(
        "mutable List<List<string>> all = new List<List<string>>();\n\
         for (int i in 0..1000000000) {{ {round} }}"
    );
    for step in 0..4 {
        refuses_at(SMALL_KIB + step * 16_000, "built-short-texts", LIST, &body);
    }
}

/// A class with more fields than what a round may build without asking.
#[test]
fn objects_of_many_fields_past_the_limit_are_refused() {
    let fields: String = (0..4000)
        .map(|k| format!("public int f{k} = {k};\n"))
        .collect();
    let body = format!(
        "mutable List<Wide> all = new List<Wide>();\n\
         for (int i in 0..1000000000) {{ all = List.append(all, new Wide()); }}\n}}\n\
         class Wide {{\n{fields}"
    );
    refuses_at(SMALL_KIB, "built-wide-objects", LIST, &body);
    // Here one part of the free memory is more than what is held back: an object counted as small goes past it.
    refuses_at(LIMIT_KIB, "built-wide-objects", LIST, &body);
}

/// What a function built is free again when it returns: here the text needs the room that the list had. Freed
/// pieces that nobody puts together would keep it. Run without the store of small pieces that glibc has per thread:
/// one of them can hold everything below it (2.41, Debian 13; MEMORY-KEPT-AFTER-USE), whatever Phorj does. In the
/// tree-walker a value that is still in use does the same.
#[test]
fn the_room_of_a_list_is_free_when_its_function_returns() {
    let body = "Output.printLine(\"{f(3000000)}\");\n\
                string s = String.repeat(\"x\", 700000000);\nOutput.printLine(\"{String.length(s)}\");\n}\n\
                function f(int n): int {\nmutable List<string> xs = [\"\"];\n\
                for (int i in 0..n) { xs = List.append(xs, \"a text that is longer than a slot {i}\"); }\n\
                return List.length(xs);";
    let imports = ["Core.List", "Core.String"];
    for leg in [None, Some("--no-jit")] {
        let (stdout, code, stderr) = run_limited_with(
            "glibc.malloc.tcache_count=0",
            1_700_000,
            "fits-again",
            &imports,
            body,
            leg,
        );
        assert_eq!(code, 0, "{leg:?}: {stderr}");
        assert!(stdout.ends_with("700000000\n"), "{leg:?}: {stdout}");
    }
}

/// Native code gives the buffer of a long text back when its function returns.
#[test]
fn long_texts_of_several_native_functions_fit() {
    let calls: String = (0..8)
        .map(|k| format!("Output.printLine(\"{{b{k}(400000)}}\");\n"))
        .collect();
    let piece = "0123456789".repeat(10);
    let functions: Vec<String> = (0..8)
        .map(|k| {
            format!(
                "function b{k}(int n): int {{\nmutable string s = \"\";\n\
                 for (int i in 0..n) {{ s = s + \"{piece}\"; }}\nreturn String.length(s) + {k};"
            )
        })
        .collect();
    let body = format!("{calls}}}\n{}", functions.join("\n}\n"));
    let (stdout, code, stderr) =
        run_limited(1_030_000, "fits-buffers", &["Core.String"], &body, None);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.ends_with("40000007\n"), "{stdout}");
}

/// One test for each way a call makes a value.
macro_rules! built {
    ($($name:ident: $built:expr;)*) => {$(
        #[test]
        fn $name() {
            check(&$built);
        }
    )*};
}

built! {
    objects_of_a_lambda_past_the_limit_are_refused: Built {
        tag: "built-by-lambda",
        imports: LIST,
        before: "List<int> many = List.fill(7, 2000);\nmutable List<List<Node>> all = new List<List<Node>>();",
        round: "all = List.append(all, List.map(many, function(int x) => new Node(x, i)));".into(),
        rest: "class Node { constructor(public int a, public int b) {}",
    };
    closures_past_the_limit_are_refused: Built {
        tag: "built-closures",
        imports: LIST,
        before: "mutable List<(int) => int> all = new List<(int) => int>();",
        round: "all = List.append(all, function(int x) => x + i);".into(),
        rest: "",
    };
    enum_values_past_the_limit_are_refused: Built {
        tag: "built-enums",
        imports: LIST,
        before: "mutable List<Shape> all = new List<Shape>();",
        round: "all = List.append(all, new Shape.Box(i, i));".into(),
        rest: "enum Shape { Box(int w, int h), Dot(int at)",
    };
    lists_of_a_hook_past_the_limit_are_refused: Built {
        tag: "built-by-hook",
        imports: LIST,
        before: "Source s = new Source();\nmutable List<List<int>> all = new List<List<int>>();",
        round: "all = List.append(all, s.row);".into(),
        rest: "class Source {\nList<int> row { get => List.fill(3, 500); }",
    };
    // Native code builds the list and hands it over.
    lists_of_native_code_past_the_limit_are_refused: Built {
        tag: "built-in-native-code",
        imports: LIST,
        before: "mutable List<List<int>> all = new List<List<int>>();",
        round: "all = List.append(all, squares(3000));".into(),
        rest: "function squares(int n): List<int> {\nmutable List<int> xs = new List<int>();\n\
               for (int i in 0..n) { xs = List.append(xs, i * i); }\nreturn xs;",
    };
    // The first look-up in a map builds its table.
    tables_of_maps_past_the_limit_are_refused: Built {
        tag: "built-tables",
        imports: &["Core.List", "Core.Map"],
        before: "List<int> many = List.fill(7, 1000);\n\
                 mutable List<Map<int, int>> all = new List<Map<int, int>>();",
        round: "Map<int, int> m = List.enumerate(many);\n\
                if (Map.has(m, 999)) { all = List.append(all, m); }".into(),
        rest: "",
    };
}

/// The caught text has no receiver then: it is written out, after what came before it.
#[test]
fn caught_output_past_the_limit_is_refused() {
    let body = "string long = String.repeat(\"x\", 5000);\n\
                string all = Output.capture(function(): void {\n\
                for (int i in 0..1000000000) { Output.print(long); }\n});\n\
                Output.printLine(\"{String.length(all)}\");";
    for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
        let (stdout, code, stderr) =
            run_limited(SMALL_KIB, "built-output", &["Core.String"], body, leg);
        assert_eq!(code, 1, "{leg:?}: {stderr}");
        assert!(stderr.contains("out of memory"), "{leg:?}: {stderr}");
        let caught = stdout.strip_prefix("before\n").expect("printed before");
        assert!(caught.len() > 10_000_000, "{leg:?}: {}", caught.len());
        assert!(caught.bytes().all(|b| b == b'x'), "{leg:?}");
    }
}

/// Nothing but brackets and commas.
#[test]
fn a_json_text_of_separators_past_the_limit_is_refused() {
    refuses_at(
        SMALL_KIB,
        "built-separators",
        &["Core.String", "Core.Json"],
        "mutable Json j = new Json.Array(new List<Json>());\n\
         for (int i in 0..40) { j = new Json.Array([j, j]); }\n\
         Output.printLine(\"{String.length(Json.stringify(j))}\");",
    );
}

#[test]
fn a_file_larger_than_the_memory_is_refused() {
    let path = std::env::temp_dir().join(format!("phorj-large-{}.txt", std::process::id()));
    let file = std::fs::File::create(&path).expect("create");
    file.set_len(3 << 30).expect("a file of holes");
    refuses_at(
        SMALL_KIB,
        "built-file",
        &["Core.File"],
        &format!(
            "string? text = File.read(\"{}\");\nOutput.printLine(\"read\");",
            path.display()
        ),
    );
    std::fs::remove_file(&path).expect("remove");
}

/// Memory for the result and what is made on the way is there.
#[test]
fn a_program_that_fits_is_not_refused() {
    for (tag, limit_kib, imports, body, wants) in [
        (
            "fits-case",
            905_000,
            &["Core.String"][..],
            "string s = String.repeat(\"é\", 12500000);\n\
             Output.printLine(\"{String.length(String.unicodeUpper(s))}\");",
            "12500000\n",
        ),
        (
            "fits-json",
            1_030_000,
            &["Core.String", "Core.Json", "Core.Result"],
            "string s = \"[\\\"\" + String.repeat(\"x\", 60000000) + \"\\\", 7]\";\n\
             Output.printLine(match (Json.parse(s)) {\n\
             Result.Success(v) => \"parsed\", Result.Failure(_) => \"no\" });",
            "parsed\n",
        ),
    ] {
        for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
            let (stdout, code, stderr) = run_limited(limit_kib, tag, imports, body, leg);
            assert_eq!(code, 0, "{tag} {leg:?}: {stderr}");
            assert_eq!(stdout, format!("before\n{wants}"), "{tag} {leg:?}");
        }
    }
}
