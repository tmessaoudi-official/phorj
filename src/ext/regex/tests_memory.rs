//! The limits on the memory compiled patterns take (`memory.rs`, DEC-884).

use super::engine::{compiled, validate, Engine, CACHE, TRIED};
use super::memory::{table, Parts, TABLE};
use super::natives::*;
use crate::value::Value;

/// How many patterns this test keeps compiled (each test has its own thread), the bytes they count for, and
/// how many were ever compiled.
fn kept() -> (usize, usize, usize) {
    CACHE.with(|c| {
        let c = c.borrow();
        (c.len(), c.bytes, c.made)
    })
}

/// The size of a compiled pattern is bounded: without a bound the memory is, and the process aborts.
#[test]
fn a_pattern_too_large_to_compile_is_refused() {
    let err = validate(&r"(?=(a))\1".repeat(200_000), Engine::Backtracking).expect_err("size");
    assert!(
        err.message.contains("too large a program"),
        "{}",
        err.message
    );
    // Many parts, each within the linear engine's own limit.
    let parts: String = (0..900)
        .map(|k| format!(r"(?=((?:\w\d|\pL\w){{60}}{k}))\1"))
        .collect();
    let err = validate(&parts, Engine::Backtracking).expect_err("parts");
    assert!(
        err.message.contains("too large a program"),
        "{}",
        err.message
    );
    // A long list of plain words is one part, whatever else the pattern holds.
    let words: String = (0..3_000).map(|k| format!("|word{k}")).collect();
    for pat in [
        format!("^(?:x{words})$"),
        format!("^(?!foo)(?:x{words})$"),
        format!(r"^(?:x{words})(\w)\1$"),
        format!(r"^(?!x)(?:x{})[\p{{L}}\p{{N}}]{{1,200}}$", &words[..500]),
    ] {
        let found = validate(&pat, Engine::Backtracking);
        assert!(found.is_ok(), "{}: {:?}", &pat[..20], found.err());
    }
    // Alternatives that are tried one by one are as many parts.
    let tried: String = (0..900)
        .map(|k| format!(r"|(?:\w\d|\pL\w){{60}}{k}"))
        .collect();
    let err = validate(&format!(r"(x{tried})\1"), Engine::Backtracking).expect_err("tried");
    assert!(
        err.message.contains("too large a program"),
        "{}",
        err.message
    );
    // A look-behind in a look-behind: each is compiled twice.
    let behind = format!("{}a{}", "(?<=".repeat(12), r"[ab]*\w{30})".repeat(12));
    let err = validate(&behind, Engine::Backtracking).expect_err("behind");
    assert!(
        err.message.contains("too large a program"),
        "{}",
        err.message
    );
    // A search keeps the place of every group at every step.
    for (pat, engine) in [
        ("(a|b)?".repeat(24_000), Engine::Linear),
        (
            format!("(?=x){}", "(a|b)?".repeat(24_000)),
            Engine::Backtracking,
        ),
    ] {
        let err = validate(&pat, engine).expect_err("groups");
        assert!(err.message.contains("too many groups"), "{}", err.message);
    }
    let routes: String = (0..500).map(|k| format!("|/route{k}/([^/]+)")).collect();
    assert!(validate(&format!("^(?:x{routes})$"), Engine::Linear).is_ok());
    assert!(validate(&format!("^(?!y)(?:x{routes})$"), Engine::Backtracking).is_ok());
    // So many that they fit only once the part is measured.
    let routes: String = (0..800).map(|k| format!("|/r{k}/([^/]+)")).collect();
    assert!(validate(&format!("^(?!y)(?:x{routes})$"), Engine::Backtracking).is_ok());
    let groups = format!("(?=x){}", "()".repeat(3_000));
    assert!(validate(&groups, Engine::Backtracking).is_ok());
    // Large counted repeats stay accepted.
    for pat in [
        r"^(?:(?=a)a){1000}$",
        r"(\w)(?:(?=\w)(?:foo|bar)\1?){200,400}",
    ] {
        assert!(validate(pat, Engine::Backtracking).is_ok(), "{pat}");
    }
}

/// A program that builds a new pattern for each input keeps only so many of them compiled.
#[test]
fn compiled_patterns_share_a_limit() {
    let mut most = 0;
    for k in 0..80 {
        let pattern = format!(r"^(?:\w\d|\pL\w){{60}}{k}$");
        let made =
            regex_compile(&[Value::Str(pattern.into())], &mut String::new()).expect("compiles");
        let subject = format!("{}{k}", "a1".repeat(60));
        let hit = regex_matches(&[made, Value::Str(subject.into())], &mut String::new());
        assert!(matches!(hit, Ok(Value::Bool(true))), "{k}: {hit:?}");
        let (count, bytes, _) = kept();
        assert!(bytes <= 1 << 30, "{count} patterns count for {bytes}");
        most = most.max(count);
    }
    assert!((8..80).contains(&most), "{most} patterns kept");
}

/// The largest pattern leaves room for others, and one that is refused takes none.
#[test]
fn the_largest_pattern_stays_compiled_beside_others() {
    let looks = r"(?=(?:\w\d|\pL\w){20})".repeat(25);
    let large = format!("{looks}{}", "()".repeat(2_800));
    for turn in 0..4 {
        for pat in [large.as_str(), "small", "(a)"] {
            compiled(pat, Engine::Backtracking).expect("compiles");
        }
        let (count, bytes, made) = kept();
        assert!(bytes >= 512 << 20, "the large one counts for {bytes}");
        assert_eq!((count, made), (3, 3), "turn {turn}");
        assert!(compiled(&format!("(b{turn}"), Engine::Backtracking).is_err());
    }
}

/// A program that goes through more patterns than fit, again and again, finds most of them compiled.
#[test]
fn a_full_cache_drops_a_few_patterns_not_all() {
    const PATTERNS: usize = 3_000;
    for _ in 0..4 {
        for k in 0..PATTERNS {
            compiled(&format!(r"^\w+{k}$"), Engine::Linear).expect("compiles");
        }
    }
    let (count, bytes, made) = kept();
    assert!(count < PATTERNS && bytes <= 1 << 30, "{count}, {bytes}");
    assert!(made < 2 * PATTERNS, "{made} compiled for {PATTERNS}");
}

/// What a pattern counts for covers its program and the tables its searches fill.
#[test]
fn a_pattern_counts_for_all_it_may_take() {
    // About 37 MB, none of it in a part.
    let bars = format!(r"^(?:(\d)\1{}x)$", "|".repeat(200_000));
    compiled(&bars, Engine::Backtracking).expect("compiles");
    assert!(kept().1 >= 37 << 20, "{}", kept().1);
    let looks = format!("^{}", "(?=[ab]*a[ab]{12}[cd]?)".repeat(2_499));
    let parts = Parts::of(&looks).count();
    assert!(parts >= 2_499, "{parts}");
    assert!(2 * parts * table(parts, TABLE) <= 256 << 20);
}

/// One large part among many small ones is no reason to refuse a pattern.
#[test]
fn parts_of_uneven_size_compile() {
    let small: String = (0..400).map(|k| format!("|k[a-z]{k}")).collect();
    let uneven = format!(r"^(?=(?:\w\d|\p{{L}}\w){{1,20}})(?:x{small})(\w)\1$");
    compiled(&uneven, Engine::Backtracking).expect("compiles");
}

/// Parts of a few MB count for that, not for the most a part may take.
#[test]
fn many_parts_of_middle_size_compile() {
    let looks = r"(?=(?:\w\d|\pL\w){10})".repeat(20);
    compiled(&format!("^{looks}a$"), Engine::Backtracking).expect("compiles");
}

/// Each part counts for its own size, not as if all were as large as the largest one.
#[test]
fn a_part_counts_for_its_own_size() {
    for k in 0..20 {
        let pat = format!(r"^(?=\w{{40}})(?:\w\d|\pL\w){{60}}{k}$");
        compiled(&pat, Engine::Backtracking).expect("compiles");
    }
    let (count, bytes, made) = kept();
    assert_eq!((count, made), (20, 20), "{bytes}");
}

/// Only a pattern that is too large is handed to an engine again, with more room.
#[test]
fn a_pattern_refused_for_another_reason_is_tried_once() {
    for engine in [Engine::Linear, Engine::Backtracking] {
        let before = TRIED.get();
        assert!(validate("(a", engine).is_err());
        assert_eq!(TRIED.get() - before, 1, "{engine:?}");
    }
}

/// What a search keeps is not there when the pattern is made: the first one asks for it, and once.
#[test]
fn a_search_asks_for_its_tables_and_its_stack() {
    use crate::value::alloc::on_machine;
    let full = Some(crate::value::faults::FAULT_OUT_OF_MEMORY.to_string());
    let made = |pattern: &str, engine| {
        on_machine(|| 64 << 20);
        compiled(pattern, engine).unwrap()
    };
    let linear = made("(a)(b)", Engine::Linear);
    on_machine(|| 1 << 20);
    assert_eq!(linear.captures_first("ab").err(), full);
    assert_eq!(linear.is_match("ab").err(), full, "still not asked for");
    on_machine(|| 8 << 20);
    assert!(linear.captures_first("ab").unwrap().is_some());
    on_machine(|| 1 << 20);
    assert_eq!(linear.is_match("ab"), Ok(true), "asked for before");

    let text = "ab".repeat(100_000);
    let repeats = made("(?:(?=a)ab)+", Engine::Backtracking);
    assert_eq!(repeats.is_match("ab"), Ok(true));
    on_machine(|| 1 << 20);
    assert_eq!(repeats.is_match("ab"), Ok(true));
    for asks in [
        repeats.find(&text).err(),
        repeats.find_all(&text).err(),
        repeats.captures_all(&text).err(),
        repeats.captures_first(&text).err(),
        repeats.is_match(&text).err(),
    ] {
        assert_eq!(asks, full);
    }
    let once = made("(?=a)ab", Engine::Backtracking);
    assert_eq!(once.is_match("ab"), Ok(true));
    on_machine(|| 1 << 20);
    assert_eq!(once.is_match(&text), Ok(true), "nothing to go back to");
}

/// Reading a pattern asks for the table of each class it names, and for the places of its scan.
#[test]
fn a_pattern_asks_for_what_reading_it_takes() {
    use super::memory::to_read;
    use crate::value::alloc::on_machine;
    for (engine, least) in [(Engine::Linear, 30_000), (Engine::Backtracking, 30_000)] {
        let (classes, plain) = (r"\w".repeat(1_000), "ab".repeat(1_000));
        assert!(to_read(&classes, engine) >= to_read(&plain, engine) + 1_000 * least);
        let folds = to_read(&format!("(?i){classes}"), engine);
        assert!(folds > to_read(&classes, engine) + 10_000_000);
    }
    // The scan alone takes 40 bytes for each byte of the text.
    let long = "a".repeat(1 << 20);
    on_machine(|| 30 << 20);
    let asked = super::engine::scan_room(&long);
    assert_eq!(
        asked,
        Err(crate::value::faults::FAULT_OUT_OF_MEMORY.to_string())
    );
    on_machine(|| 50 << 20);
    assert_eq!(super::engine::scan_room(&long), Ok(()));
}
