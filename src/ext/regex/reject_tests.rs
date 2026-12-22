//! Tests of the reject scans (`reject.rs`).

use super::*;

#[test]
fn portable_syntax_passes_both_scans() {
    for p in [
        r"[a-z]+",
        r"[^\]]",
        r"\p{L}+",
        r"[\[\]]",
        r"x{2,3}",
        r"(?i)a",
        r"(?P<n>a)b",
        r"\bword\b",
        r"[a-]",
        r"a\{b",
        r"(?<y>\d{4})-(?<m>\d{2})",
        r"[+]+",
        r"\+",
        r"a|b|c",
        r"(a|b|c)|d",
    ] {
        assert_eq!(pcre_divergent(p), None, "{p}");
        assert_eq!(linear_unsupported(p), None, "{p}");
    }
}

#[test]
fn divergent_syntax_is_named() {
    for p in [
        r"[[ab]]",
        r"[a-z&&[^aeiou]]",
        r"[a-z--b]",
        r"[a~~b]",
        r"[[:alpha:]]",
        r"a\v",
        r"\V",
        r"a\h",
        r"\Hx",
        r"[\h]",
        r"(?-u)\w",
        r"(?u)a",
        r"(?R)a",
        r"\<a",
        r"a\>",
        r"\b{start}",
        r"\Qa\E",
        r"(?#c)a",
        r"(?|a)",
        r"(?'n'a)",
        r"(?P=n)",
        r"(?P>n)",
        r"(?C)a",
        r"\X",
        r"\N",
        r"\0",
        r"\e",
        r"\cA",
        // fancy-regex 0.15 (`\O`) and 0.18 (`(?~…)`) began accepting these; PCRE still refuses them.
        r"a\Ob",
        r"(?~abc)",
        r"a\u0041",
        r"\u{41}",
        r"\U00000041",
        r"[\u0041]",
        // PCRE2 10.43 made these quantifiers; 10.42 (CI's ubuntu-24.04) reads them as literal text.
        r"x{,2}y",
        r"x{ 2}y",
        r"x{2 }y",
        r"x{1 , 2}y",
        "x{\t2}y",
        r"x{ ,2}y",
        r"\d{ 2}",
        r"a\\{ 2}",
        // `fancy-regex` takes the rest as one branch, PCRE refuses the pattern.
        r"^(a)?(?(1)b|c|d)$",
        r"(a)?(?(1)(b|c)|[|]|\||d)",
        // A quantifier to `fancy-regex`, literal text under PCRE.
        r"x{,}y",
        // PCRE back-references; `fancy-regex` calls the group for the first and refuses the others.
        r"(a|b)\g1",
        r"(a|b)\g{1}",
        r"(a|b)\g{-1}",
    ] {
        assert!(
            pcre_divergent(p).is_some(),
            "{p} must be rejected on both engines"
        );
    }
}

#[test]
fn brace_forms_every_pcre2_reads_alike_are_not_divergent() {
    for p in [
        r"x{2}",
        r"x{2,}",
        r"x{2,3}",
        r"x{ }y",
        r"x{ , }y",
        r"x{2 3}y",
        r"[{ 2}]",
        r"a\{ 2}",
        r"(a)?(?(1)(?:b|c|e)|d)|f|g",
        r"(a)?(?(1)[|]\||d)",
        r"\p{L}",
        r"\x{41}",
        r"\x{ 41}",
        r"\p{ L}",
        r"[x{,}]",
        r"x\{,}y",
    ] {
        assert_eq!(pcre_divergent(p), None, "{p}");
    }
}

#[test]
fn linear_only_syntax_is_named() {
    for p in [
        r"a++",
        r"a(?=b)",
        r"(a)\1",
        r"a\R",
        r"a\Z",
        r"a{,3}b",
        r"(?>a)b",
        r"a*+",
        r"(?<=a)b",
        r"\k<n>",
        r"(*ACCEPT)a",
    ] {
        assert!(
            linear_unsupported(p).is_some(),
            "{p} must be linear-rejected"
        );
    }
}
