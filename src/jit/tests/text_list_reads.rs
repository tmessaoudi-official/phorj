//! `xs[i]` on a list of texts that came in through a parameter: after a few reads by the helper the inline code
//! reads a flat copy (`handles/list_copies.rs`). Every program runs on the three engines.

use super::hot_loops::{engines, program};
use crate::jit::handles::take_list_reads;

/// The output of `main` beside `functions`, natively, and how many texts the helper read.
#[track_caller]
fn run(functions: &str, main: &str) -> (Result<String, String>, usize) {
    take_list_reads();
    let (out, cache, _) = engines(&program(&["List", "String"], functions, main));
    assert!(cache.hits > 0, "nothing ran natively: {functions}");
    (
        out.map(|o| o.trim_end_matches('\n').to_string()),
        take_list_reads(),
    )
}

const FILL: &str = "function fill(int n, string add): List<string> { mutable List<string> xs = new List<string>(); \
    mutable int i = 0; while (i < n) { xs = List.append(xs, \"{add}{i}\"); i = i + 1; } return xs; }\n";

#[test]
fn most_reads_are_inline() {
    let work = "function work(int n, List<string> xs): int { mutable int t = 0; mutable int i = 0; \
        while (i < n) { t = t * 3 % 1000003 + String.length(xs[i % 50].trimAscii()); i = i + 1; } return t; }";
    let (out, slow) = run(
        &format!("{FILL}{work}"),
        "Output.printLine(\"{work(9000, fill(50, \"\\t\"))}\");",
    );
    assert!(out.is_ok(), "{out:?}");
    assert_eq!(
        slow, 100,
        "reads by the helper: twice the length, then the copy"
    );
}

/// Ten lists in turn share eight places, one of them with a long text; each read gives the text of its own list.
#[test]
fn many_lists_in_turn() {
    let names: Vec<String> = (0..10).map(|i| format!("l{i}")).collect();
    let params: Vec<String> = names.iter().map(|l| format!("List<string> {l}")).collect();
    let reads: Vec<String> = names
        .iter()
        .map(|l| format!("if (String.contains({l}[i % 7], \"{l}-3\")) {{ t = t + 1; }}"))
        .collect();
    let work = format!(
        "function work(int n, {}): int {{ mutable int t = 0; mutable int i = 0; \
         while (i < n) {{ {} i = i + 1; }} return t; }}",
        params.join(", "),
        reads.join(" ")
    );
    let args: Vec<String> = names
        .iter()
        .map(|l| match l.as_str() {
            "l4" => "fill(7, \"l4-3 and more than twenty-two bytes\")".to_string(),
            l => format!("fill(7, \"{l}-\")"),
        })
        .collect();
    let (out, _) = run(
        &format!("{FILL}{work}"),
        &format!("Output.printLine(\"{{work(700, {})}}\");", args.join(", ")),
    );
    assert_eq!(out.unwrap(), (9 * 100 + 700).to_string());
}

/// A text taken from the copy stays right after its list is gone and others were copied.
#[test]
fn a_text_outlives_its_list() {
    let functions = "function last(int n, List<string> xs): string { mutable string s = \"\"; mutable int i = 0; \
            while (i < n) { s = xs[i % 3]; i = i + 1; } return s; }\n\
        function work(int n): string { mutable string all = \"\"; mutable int i = 0; \
            while (i < n) { string s = last(40 + i, fill(3, \"r{i}-\")); string u = last(41, fill(3, \"other{i}-\")); \
            all = all + s + u + \" \"; i = i + 1; } return all; }";
    let (out, _) = run(&format!("{FILL}{functions}"), "Output.printLine(work(30));");
    let want: Vec<String> = (0..30)
        .map(|i| format!("r{i}-{}other{i}-1 ", i % 3))
        .collect();
    assert_eq!(out.unwrap(), want.concat());
}

#[test]
fn past_the_end_is_the_fault_of_the_vm() {
    let work =
        "function work(int n, List<string> xs): int { mutable int t = 0; mutable int i = 0; \
        while (i < n) { t = t + String.length(xs[i / 100]); i = i + 1; } return t; }";
    let (out, _) = run(
        &format!("{FILL}{work}"),
        "Output.printLine(\"{work(300, fill(3, \"\"))}\"); Output.printLine(\"{work(301, fill(3, \"\"))}\");",
    );
    assert!(out.unwrap_err().contains("list index out of range"));
}
