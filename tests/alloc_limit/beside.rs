//! What an engine makes beside the values of the program: the copy a comparison reads, the output of a
//! task, a text native code cuts, what a child writes, a line of a log, the text of a fault.

use super::{run_limited, LIMIT_KIB};

/// `big` is made, and what `last` makes of it is refused. The `body` may close `main` and leave a
/// declaration open for the closing brace of the program.
fn refused(tag: &str, imports: &[&str], big: &str, last: &str) {
    let body = format!("{big}\nOutput.printLine(\"made\");\n{last}");
    for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
        let (stdout, code, stderr) = run_limited(LIMIT_KIB, tag, imports, &body, leg);
        let shown: String = stderr.chars().take(400).collect();
        assert_eq!(code, 1, "{tag} {leg:?}: {shown}");
        assert!(shown.contains("out of memory"), "{tag} {leg:?}: {shown}");
        assert_eq!(stdout, "before\nmade\n", "{tag} {leg:?}");
    }
}

/// A `Deque` that was popped at the front is compared by a copy of what is left.
#[test]
fn a_comparison_with_no_room_for_its_copies_is_refused() {
    refused(
        "beside-compare",
        &["Core.List", "Core.Deque"],
        "List<int> many = List.fill(7, 16000000);\n\
         var a = new Deque(many);\nvar b = new Deque(many);\n\
         discard a.popFront();\ndiscard b.popFront();",
        "Output.printLine(\"{a == b}\");",
    );
}

/// The output of a task joins the output of the program when the task ends.
#[test]
fn the_output_of_tasks_past_the_limit_is_refused() {
    let body = "string big = String.repeat(\"x\", 30000000);\n\
                for (int i in 0..1000) {\n\
                Task<int> t = spawn noisy(big);\ndiscard t.join();\n}\n}\n\
                function noisy(string s): int {\nOutput.print(s);\nreturn 1;";
    for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
        let (stdout, code, stderr) =
            run_limited(LIMIT_KIB, "beside-tasks", &["Core.String"], body, leg);
        assert_eq!(code, 1, "{leg:?}: {stderr}");
        assert!(stderr.contains("out of memory"), "{leg:?}: {stderr}");
        let of_tasks = stdout.strip_prefix("before\n").expect("printed before");
        assert!(of_tasks.len() >= 30_000_000, "{leg:?}: {}", of_tasks.len());
        assert!(of_tasks.bytes().all(|b| b == b'x'), "{leg:?}");
    }
}

#[test]
fn texts_cut_in_compiled_code_past_the_limit_are_refused() {
    refused(
        "beside-trim",
        &["Core.String", "Core.List"],
        "string big = String.repeat(\" a\", 60000000) + \" \";",
        "Output.printLine(\"{cut(big, 1000)}\");\n}\n\
         function cut(string big, int n): int {\nmutable List<string> all = [\"\"];\n\
         for (int i in 0..n) { all = List.append(all, String.trim(big)); }\nreturn List.length(all);",
    );
}

/// `maxOutput: 0` is no bound, so the bound is the memory.
#[test]
fn what_a_child_writes_past_the_limit_is_refused() {
    refused(
        "beside-child",
        &[
            "Core.String",
            "Core.Process",
            "Core.Process.ProcessOptions",
            "Core.Process.ProcessError",
        ],
        "",
        "try {\nvar r = Process.runWith(\"head\", [\"-c\", \"3000000000\", \"/dev/zero\"],\n\
         new ProcessOptions(maxOutput: 0));\n\
         Output.printLine(\"{String.length(r.stdout)}\");\n\
         } catch (ProcessError e) { Output.printLine(\"caught\"); }",
    );
}

#[test]
fn a_log_line_past_the_limit_is_refused() {
    refused(
        "beside-log",
        &["Core.String", "Core.Log"],
        "string big = String.repeat(\"x\", 700000000);",
        "Log.info(big);",
    );
}

#[test]
fn the_message_of_an_uncaught_error_past_the_limit_is_refused() {
    refused(
        "beside-uncaught",
        &["Core.String", "Core.Error"],
        "string big = String.repeat(\"x\", 500000000);",
        "discard spawn bad(big);\n}\n\
         class BadError implements Error { constructor(public string message) {} }\n\
         function bad(string s): int throws BadError {\nthrow new BadError(s);",
    );
}
