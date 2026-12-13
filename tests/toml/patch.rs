//! R9d — `Toml.render(root, original: text)` (`docs/specs/2026-12-12-toml.md` § Render with
//! `original:`): properties 1 and 2 over every valid suite case, in LF and in CRLF, on the three legs.
//! The hand cases for each placement rule are in `patch_hand.rs`.

use super::patch_kit::run;
use super::{cases, suite};

/// For every valid case (in four parts), written behind a sentinel comment, in LF and again in CRLF:
/// - property 1: the unchanged value gives the text back, byte for byte;
/// - one new root key gives the text with exactly that line added (every other byte copied, so the
///   statement scan and the CRLF position map are exercised, not only the unchanged shortcut);
/// - property 2: eight generated edits (every scalar changed, every other key removed, every plain
///   key removed, a key added to every table, a key removed and one added in every table, an entry
///   added to and one removed from every array of tables, a type change at the root) each read back
///   as the edited value AND keep the sentinel. A patch that does not read back is written fresh
///   (the safety net), which drops the sentinel, so the net firing anywhere fails this test.
fn patch_part(part: usize) {
    let valid: Vec<String> = cases()
        .into_iter()
        .filter(|n| n.starts_with("valid/"))
        .collect();
    assert_eq!(valid.len(), 208);
    let root = suite();
    let mut failures = Vec::new();
    let mut ran = 0;
    let mut crlf = 0;
    for chunk in valid[part * 52..(part + 1) * 52].chunks(26) {
        let body: String = chunk
            .iter()
            .map(|n| format!("patchCase(\"{}\");\n", root.join(n).display()))
            .collect();
        let out = run(&body);
        let mut lines = out.lines();
        for n in chunk {
            assert_eq!(
                lines.next().unwrap_or_default(),
                format!("CASE {}", root.join(n).display())
            );
            for form in ["LF", "CRLF"] {
                let line = lines.next().unwrap_or_default();
                if line == "SKIP-CRLF" && form == "CRLF" {
                    continue;
                }
                ran += 1;
                if form == "CRLF" {
                    crlf += 1;
                }
                if line != "PASS" {
                    failures.push(format!("{n} ({form}): {line}"));
                }
            }
        }
    }
    assert_eq!(ran - crlf, 52, "every valid case of part {part} ran in LF");
    assert!(
        crlf >= 48,
        "the CRLF form ran for {crlf} cases of part {part}"
    );
    assert!(
        failures.is_empty(),
        "{} of {ran} texts fail:\n{}",
        failures.len(),
        failures
            .iter()
            .take(30)
            .map(|f| format!("  {f}\n"))
            .collect::<String>()
    );
}

// The 208 valid cases in four parts of 52, so the parts run side by side.
#[test]
fn patch_keeps_the_text_and_reads_back_part_1() {
    patch_part(0);
}

#[test]
fn patch_keeps_the_text_and_reads_back_part_2() {
    patch_part(1);
}

#[test]
fn patch_keeps_the_text_and_reads_back_part_3() {
    patch_part(2);
}

#[test]
fn patch_keeps_the_text_and_reads_back_part_4() {
    patch_part(3);
}
