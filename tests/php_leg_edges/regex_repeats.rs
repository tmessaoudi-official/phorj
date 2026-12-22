//! Repeats that PCRE and the native engines read differently are refused, by the kernel and by the
//! generated PHP alike.

use crate::{agrees, faults, program};

const REFUSED: &[&str] = &[
    // Nothing to repeat: PCRE has no such pattern, or repeats a position once.
    "^*a",
    "a$+",
    "\\\\b?a",
    "\\\\A{2}a",
    "a**",
    "a+*",
    // A turn that matches nothing: the engines keep different captures, or stop at different turns.
    "(a*)*",
    "(a|b*)*c",
    "(a?)+",
    "(|a)+",
    "(?:|a)*b",
    "(a){0}b",
    // A capture whose whole body is one lazy repeat, repeated.
    "(a+?)*b",
];

const TAKEN: &[&str] = &[
    "(a)*",
    "(a+)*b",
    "(?:a|b)+",
    "(a?)b",
    "(a{2,3})+",
    "a{2}",
    "a+?b",
    "(?:a?b)*",
    "[*+?]+",
    "\\\\*+",
    "^a",
    "\\\\ba",
    "(a*)",
];

fn pattern(p: &str, constructor: &str, call: &str) -> String {
    let p = p.replace('{', "\\{").replace('}', "\\}");
    program(
        &["Core.Regex"],
        "",
        &format!("string p = \"{p}\"; Regex re = Regex.{constructor}(p); {call}"),
    )
}

#[test]
fn a_repeat_the_engines_read_differently_is_refused_on_every_leg() {
    let call = "Output.printLine(\"{Regex.matches(re, \"ab\")}\");";
    for p in REFUSED {
        for constructor in ["compile", "compileBacktracking"] {
            faults(&pattern(p, constructor, call), "unsupported regex");
        }
    }
}

#[test]
fn an_ordinary_repeat_is_taken_on_every_leg() {
    let call = "discard Regex.matches(re, \"ab\"); Output.printLine(\"ok\");";
    for p in TAKEN {
        for constructor in ["compile", "compileBacktracking"] {
            agrees(&pattern(p, constructor, call), "ok\n");
        }
    }
}
