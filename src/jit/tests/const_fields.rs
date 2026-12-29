//! Classes with fields that are no constructor parameter: each starts with a constant (DEC-834).

use super::*;

const HEAD: &str =
    "package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n";

/// `main` prints `work(400)`: natively, which must agree with the VM, and how many calls ran so.
fn hits(classes: &str, work: &str) -> u64 {
    let p = compile_source(&format!(
        "{HEAD}{classes}\nfunction work(int n): int {{ {work} }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{work(400)}}\"); }}"
    ));
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&p).with_jit(cache.clone()).run();
    let vm = crate::vm::Vm::new(&p).run().expect("the VM runs it");
    assert_eq!(native.expect("native code runs it"), vm);
    let hits = cache.borrow().hits;
    hits
}

const COUNTER: &str = "class Counter { private mutable int state = 0; private mutable int low = -7; \
    constructor(int seed) { mutable int s = seed ^ 99; if (s == 0) { s = 5; } this.state = s; } \
    function next(): int { this.state = (this.state * 31 + this.low) & 1048575; return this.state; } }";

#[test]
fn numbers_that_start_with_a_constant_are_native() {
    let used = "Counter c = new Counter(n); mutable int t = 0; \
        for (int i in 0..n) { t = t + c.next(); } return t;";
    assert!(hits(COUNTER, used) > 0);
    let made = "mutable int t = 0; for (int i in 0..n) { Counter c = new Counter(i); \
        t = t + c.next(); } return t;";
    assert!(hits(COUNTER, made) > 0);
}

/// The layout sorts the names, the constructor takes its parameters in its own order, and with more than
/// eight fields the object has two slots.
#[test]
fn each_field_keeps_its_own_place() {
    let class = "class Many { private int h = 1; private int b = 20; private int j = 300; private int d = -4000; \
        private int k = 50000; private int a = 600000; private int z = 7000000; \
        constructor(private int m, private int c, private int x) {} \
        function sum(): int { return this.a * 2 + this.b * 3 + this.c * 5 + this.d * 7 + this.h * 11 \
            + this.j * 13 + this.k * 17 + this.m * 19 + this.x * 23 + this.z * 29; } }";
    let work = "mutable int t = 0; for (int i in 0..n) { Many m = new Many(i, i + 1, i * 3); \
        t = t + m.sum(); } return t;";
    assert!(hits(class, work) > 0);
}

/// Texts: the write of the constant must not give back what an earlier object left in the slot.
#[test]
fn texts_that_start_with_a_constant_are_native() {
    let class =
        "class Label { private mutable string head = \"<\"; private mutable string tail = \">\"; \
        constructor(private string text) {} \
        function mark(int i): int { this.head = \"{i}:\"; return i; } \
        function size(): int { return String.length(this.head + this.text + this.tail); } }";
    let work = "mutable int t = 0; for (int i in 0..n) { string own = \"text {i} and {i * 7}\"; \
        Label a = new Label(\"a{i}\"); if (i % 3 == 0) { t = t + a.mark(i); } Label b = new Label(\"b{i * i}\"); \
        t = t + a.size() * 3 + b.size() + String.length(own); } return t;";
    let with_import = format!("import Core.String;\n{class}");
    assert!(hits(&with_import, work) > 0);
}

/// The kind of each constant is the kind of its own field.
#[test]
fn a_number_and_a_text_keep_their_kinds() {
    let class = "import Core.String;\nclass Tag { private mutable int count = 41; private string word = \"abc\"; \
        constructor(private int own) {} \
        function size(): int { this.count = this.count + 1; \
            return this.count * 1000 + String.length(this.word + \"-{this.own}\"); } }";
    let work = "mutable int t = 0; for (int i in 0..n) { Tag g = new Tag(i); t = t + g.size() + g.size(); } return t;";
    assert!(hits(class, work) > 0);
}

/// Two parents that share a base: the constructor takes the field of the base twice, the object has it once.
#[test]
fn a_field_two_parents_share_stays_right() {
    let work =
        "mutable int t = 0; for (int i in 0..n) { D d = new D(i, i + 1); t = t + d.g(); } return t;";
    for own in ["", "protected int y = 7; "] {
        let classes = format!(
            "open class Base {{ constructor(protected int x) {{}} }} open class L extends Base {{ {own}}} \
             open class R extends Base {{}} class D extends L, R {{ function g(): int {{ return this.x; }} }}"
        );
        assert_eq!(hits(&classes, work), 0, "{own}");
    }
}

/// A field that gets its value from the constructor's body, a list, or an expression: the VM still answers.
#[test]
fn other_starts_stay_right() {
    let work =
        "mutable int t = 0; for (int i in 0..n) { Odd o = new Odd(i); t = t + o.sum(); } return t;";
    for class in [
        "class Odd { private int a; constructor(int s) { this.a = s * 2; } function sum(): int { return this.a; } }",
        "class Odd { private int a = 3 * 4; private int b = 1; constructor(private int s) {} \
         function sum(): int { return this.a + this.b + this.s; } }",
        "class Odd { private List<int> a = [1, 2]; constructor(private int s) {} \
         function sum(): int { return this.a[1] + this.s; } }",
        "class Odd { private bool a = true; constructor(private int s) {} \
         function sum(): int { if (this.a) { return this.s; } return 0; } }",
    ] {
        assert_eq!(hits(class, work), 0, "{class}");
    }
}
