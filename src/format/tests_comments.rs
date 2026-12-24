//! Where `phg format` puts a comment: beside the code it was written beside, above what follows it, or
//! at the end of the block it closes.

use super::tests::{assert_idempotent, fmt};

/// `body` is printed as it stands, in `main`.
fn keeps(body: &str) {
    let src = format!("package Main;\n\nfunction f(): void {{\n{body}}}\n");
    assert_eq!(fmt(&src), src);
}

#[test]
fn a_comment_beside_a_statement_stays_beside_it() {
    keeps("    int a = 1; // one\n    int b = 2; /* two */\n    // three\n    int c = 3; // c\n");
    keeps("    if (true) { // then\n        g(); // call\n    } else { // else\n        g();\n    } // after\n");
}

#[test]
fn a_comment_beside_or_under_an_attribute_stays_there() {
    let src = "package Main;

// first
#[Tag([1, 2])] // beside
// between
#[Entry(kind: EntryKind.Cli)] /* one */
// under
function main(): void {
    // in
    g();
}

#[Attribute] // a
class Tag {
    #[Other] // m
    // n
    function f(): void {
    }
}
";
    assert_eq!(fmt(src), src);
}

#[test]
fn a_comment_at_the_end_of_a_block_stays_inside() {
    keeps("    g();\n    // last\n    /* very last */\n");
    keeps("    if (true) {\n        g();\n        // last\n    } else if (false) {\n        // only\n    } else {\n        // else\n    }\n");
    keeps("    try {\n        // t\n    } catch (Error e) {\n        // c\n    } finally {\n        // f\n    }\n    g();\n");
    keeps("    for (int i in [1]) {\n        // loop\n    }\n    while (true) {\n        g();\n        // w\n    }\n");
    keeps("    if (g(function(): int { return 1; })) {\n    } else {\n        // else\n    }\n    // end\n");
}

#[test]
fn a_comment_in_a_declaration_stays_with_its_member() {
    let src = "package Main; // main

import Core.Output; // out
import Core.Text;

// why
enum Suit { // open
    // first
    Hearts, // red
    /** Black. */
    Spades // black
    // end
}

interface Shape {
    // area
    function area(): float; // m2
    /* end */
}

class None {
    // nothing
}

class Box implements Shape {
    // side
    float side; // metres
    int twice {
        get => 2; // two
        // end
    }
    // make
    constructor(float side) {
        // set
    }
    function area(): float { // compute
        return 1.0;
    }
    // end
}

trait T {
    // nothing
}
// footer
";
    assert_eq!(fmt(src), src);
}

#[test]
fn a_block_comment_keeps_its_shape_under_a_new_margin() {
    let src = "package Main;\nfunction f(): void {\n  if (true) {\n          /*\n           * star\n             deeper\n\n           */\n    g();\n  }\n}\n";
    let out = fmt(src);
    let want = "        /*\n         * star\n           deeper\n\n         */\n        g();\n";
    assert!(out.contains(want), "{out}");
    assert_idempotent(src);
}

#[test]
fn comments_inside_an_expression_are_kept_and_settle_at_once() {
    let src = "package Main;\nfunction f(): void {\n    g(1, // one\n      2 /* two */); // call\n    var m = match (1) {\n        1 => 2, // m1\n        default => 3 // m2\n    }; // m\n}\n";
    let out = fmt(src);
    for c in ["// one", "/* two */", "// call", "// m1", "// m2", "// m"] {
        assert!(out.contains(c), "lost `{c}`:\n{out}");
    }
    assert_idempotent(src);
}
