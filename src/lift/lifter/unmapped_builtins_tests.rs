//! Parity review C2 — the lifter copies a PHP builtin phorj has no counterpart for VERBATIM
//! (`strrev($s)` stays `strrev(s)`), with no marker, so the draft fails `phg check` with a bare
//! "unknown function" the reader must trace back. The lifter's contract: what it cannot do is said
//! loudly, in a `// CANNOT LIFT:` note.

use crate::lift::lifter::lift_source;

fn lifted(src: &str) -> String {
    lift_source(src).unwrap_or_else(|e| panic!("expected a lift, refused: {e}\n{src}"))
}

#[test]
fn an_unmapped_php_builtin_is_named_in_a_cannot_lift_note() {
    let out = lifted("<?php\nfunction f(string $s): string { return strrev($s) . nl2br($s); }\n");
    assert!(
        out.contains("// CANNOT LIFT: PHP function `strrev()`"),
        "{out}"
    );
    assert!(
        out.contains("// CANNOT LIFT: PHP function `nl2br()`"),
        "{out}"
    );
}

#[test]
fn the_empty_language_construct_is_named_too() {
    let out = lifted("<?php\nfunction f(string $s): bool { return empty($s); }\n");
    assert!(
        out.contains("// CANNOT LIFT: PHP function `empty()`"),
        "{out}"
    );
}

#[test]
fn a_mapped_builtin_a_method_call_and_a_user_function_are_not_named() {
    let out = lifted(
        "<?php\nfunction helper(string $s): string { return $s; }\n\
         function f(string $s): string { return strtoupper(helper($s)); }\n",
    );
    assert!(!out.contains("CANNOT LIFT"), "{out}");
}

#[test]
fn each_name_is_noted_once_in_first_seen_order() {
    let out = lifted(
        "<?php\nfunction f(string $s): string { return strrev($s) . nl2br($s) . strrev($s); }\n",
    );
    assert_eq!(out.matches("PHP function `strrev()`").count(), 1, "{out}");
    assert!(
        out.find("`strrev()`").unwrap() < out.find("`nl2br()`").unwrap(),
        "{out}"
    );
}

#[test]
fn a_file_call_on_a_php_stream_is_refused() {
    for call in [
        "file_put_contents('php://stderr', $s)",
        "file_put_contents(\"php://output/$s\", 'x')",
        "file_exists('DATA:text/plain,x')",
        "rename($s, 'ftp://host/f')",
        "file_put_contents('php:' . '//stderr', $s)",
        "file_put_contents('php://' . 'filter/' . $s, 'x')",
        "file_put_contents($s === '' ? 'php://stdout' : $s, 'x')",
        "file_put_contents($s ?: 'php://stdout', 'x')",
        "file_put_contents($o ?? 'php://stdout', 'x')",
        "file_put_contents(sprintf('php://%s', $s), 'x')",
        "file_put_contents(match ($s) { 'a' => 'b', default => 'php://stdout' }, 'x')",
    ] {
        let src = format!("<?php\nfunction f(string $s, ?string $o): void {{ {call}; }}\n");
        let e = lift_source(&src).expect_err(&src);
        assert!(e.to_string().contains("names a PHP stream"), "{e}");
    }
    for call in [
        "file_put_contents($s, 'php://output')",
        "file_exists('a/b://c')",
        "file_exists('C://x')",
        "file_exists($s . 'php://x')",
        "file_exists('php:' . $s . '//x')",
        "rename($s, 'data')",
    ] {
        let out = lifted(&format!(
            "<?php\nfunction f(string $s): void {{ {call}; }}\n"
        ));
        assert!(!out.contains("CANNOT LIFT"), "{out}");
    }
}

/// A stream name that reaches the call through a variable or a constant is named at the head of the draft.
#[test]
fn a_stream_name_beside_a_file_call_is_noted() {
    const NOTE: &str = "// verify: PHP opens a stream for `php://stdout`;";
    for src in [
        "<?php\nfunction f(): void { $o = 'php://stdout'; file_put_contents($o, 'x'); }\n",
        "<?php\nfinal class L { private const OUT = 'php://stdout'; public function f(): void { file_put_contents(self::OUT, 'x'); } }\n",
    ] {
        let out = lifted(src);
        assert!(out.contains(NOTE), "{out}");
    }
    let out = lifted("<?php\nfunction f(): string { return 'php://stdout'; }\n");
    assert!(!out.contains(NOTE), "{out}");
}
