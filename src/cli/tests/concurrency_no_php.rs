//! `phg transpile` refuses every use of green threads (`E-CONCURRENCY-NO-PHP`), wherever the program
//! writes it. Only a `spawn` expression used to be refused, so a program that held a `Channel` and no
//! `spawn` was turned into PHP calling a class that does not exist.
use super::super::*;
use super::wp;

fn refusal(src: &str) -> String {
    let checked = cmd_check(src);
    assert!(checked.is_ok(), "the program is valid: {checked:?}\n{src}");
    cmd_transpile(src).expect_err(src)
}

/// Each program names `Channel`, `Task` or `spawn` in one position only.
#[test]
fn every_use_of_green_threads_is_refused() {
    let main = "function main(): void { }\n";
    let cases: &[(&str, &str, &str)] = &[
        ("a buffered channel in main", "Channel", "function main(): void { Channel<int> c = Channel.create(); c.send(1); }"),
        ("an unused parameter", "Channel", "function f(Channel<int> c): void { }"),
        ("an unused return type", "Task", "function f(Task<int> t): Task<int> { return t; }"),
        ("an optional type", "Task", "function f(Task<int>? t): void { }"),
        ("a type argument", "Channel", "function f(List<Channel<int>> cs): void { }"),
        ("a type argument of a class", "Channel", "class Box<T> { constructor(public T v) {} }\nfunction f(Box<Channel<int>> b): void { }"),
        ("a function type", "Channel", "function f((Channel<int>) => int g): void { }"),
        ("a tuple type", "Task", "function f((int, Task<int>) p): void { }"),
        ("a type alias", "Channel", "type Ints = Channel<int>;"),
        ("a field", "Channel", "class A { constructor(private Channel<int> c) {} }"),
        ("a method body", "Channel", "class A { function f(): void { Channel<int> c = Channel.create(); c.send(1); } }"),
        ("a trait body", "Channel", "trait T { function f(): void { Channel<int> c = Channel.create(); c.send(1); } }"),
        ("an interface method", "Task", "interface I { function f(Task<int> t): void; }"),
        ("an enum payload", "Channel", "enum E { One(Channel<int> c), Two }"),
        ("a lambda parameter", "Task", "function f(): void { var g = function(Task<int> t): int => t.join(); }"),
        ("a spawn in a lambda", "spawn", "function one(): int { return 1; }\nfunction f(): void { var g = function(): int => (spawn one()).join(); }"),
        ("a spawn in a field initializer", "spawn", "function one(): int { return 1; }\nclass A { int n = (spawn one()).join(); }"),
        ("a spawn in an unused trait", "spawn", "function one(): int { return 1; }\ntrait T { function f(): int { return (spawn one()).join(); } }"),
    ];
    for (what, word, body) in cases {
        let src = if body.contains("function main") {
            wp(body)
        } else {
            wp(&format!("{body}\n{main}"))
        };
        let err = refusal(&src);
        assert!(err.contains("[E-CONCURRENCY-NO-PHP]"), "{what}: {err}");
        assert!(
            err.contains(&format!("`{word}` cannot be")),
            "{what}: {err}"
        );
    }
}

/// The refusal says where the first use is.
#[test]
fn the_refusal_names_the_line() {
    let src = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\nfunction f(Channel<int> c): void { }\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void { }\n";
    let err = refusal(src);
    assert!(err.starts_with("transpile error at 5:12:"), "{err}");
}

/// A type parameter may carry the name; it is not the channel type.
#[test]
fn a_type_parameter_of_that_name_is_not_a_channel() {
    let src = wp("function same<Task>(Task x): Task { return x; }\nfunction main(): void { int n = same(3); }");
    if cmd_check(&src).is_ok() {
        cmd_transpile(&src).expect("no green thread is used");
    }
}
