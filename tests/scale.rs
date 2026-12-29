//! The tools take time in line with the size of a file, not with its square.

use std::fmt::Write;
use std::time::{Duration, Instant};

/// Four times the input takes four times as long, or sixteen when each part reads all the others. The other tests run
/// beside this one and only ever add time, so what counts is the shortest of up to three runs of each size.
fn grows_with_its_input(what: &str, small: usize, run: impl Fn(usize)) {
    let time = |n: usize| {
        let started = Instant::now();
        run(n);
        started.elapsed()
    };
    let (mut one, mut four) = (Duration::MAX, Duration::MAX);
    for _ in 0..3 {
        one = one.min(time(small));
        four = four.min(time(4 * small));
        if four < one * 10 + Duration::from_secs(1) {
            return;
        }
    }
    panic!("{what}: {small} in {one:?}, four times as many in {four:?}");
}

fn lines(n: usize, head: &str, line: impl Fn(&mut String, usize), tail: &str) -> String {
    let mut out = String::from(head);
    (0..n).for_each(|i| line(&mut out, i));
    out + tail
}

#[test]
fn a_php_file_is_lifted_in_line_with_its_size() {
    let head = "<?php\nfunction f(): int {\n$t = 0;\n";
    let tail = "return $t;\n}\n";
    grows_with_its_input("closures in one function", 4_000, |n| {
        let line = |s: &mut String, i| writeln!(s, "$f{i} = fn(int $a): int => $a + {i};").unwrap();
        assert!(phorj::lift::lifter::lift_source(&lines(n, head, line, tail)).is_ok());
    });
    grows_with_its_input("variables of many blocks", 4_000, |n| {
        let line = |s: &mut String, i| {
            writeln!(s, "$v{i} = {i};\nif ($t > {i}) {{ $t += $v{i}; }}").unwrap();
        };
        assert!(phorj::lift::lifter::lift_source(&lines(n, head, line, tail)).is_ok());
    });
    grows_with_its_input("classes that never end", 20_000, |n| {
        let source = lines(n, "<?php\n", |s, _| s.push_str("class A "), "");
        assert!(phorj::lift::lifter::lift_source(&source).is_err());
    });
}

#[test]
fn a_file_is_formatted_in_line_with_its_size() {
    grows_with_its_input("comments in braces", 5_000, |n| {
        let line = |s: &mut String, i| {
            writeln!(
                s,
                "function f{i}(): int {{\n    // {i}\n    return {i};\n}}\n"
            )
            .unwrap();
        };
        let source = lines(n, "package Main;\n\n", line, "");
        assert!(phorj::format::format(&source).is_ok());
    });
}
