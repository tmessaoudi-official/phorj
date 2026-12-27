use super::*;

#[test]
fn pinned_console_println_slot() {
    let r = registry();
    assert_eq!(r[CONSOLE_PRINTLN].module, "Core.Output");
    assert_eq!(r[CONSOLE_PRINTLN].name, "printLine");
}

#[test]
fn index_lookups_resolve_console_println() {
    assert_eq!(index_of("Core.Output", "printLine"), Some(CONSOLE_PRINTLN));
    assert_eq!(index_of("Core.Output", "nope"), None);
}

#[test]
fn console_println_appends_line() {
    let mut out = String::new();
    let r = console_println(&[Value::Str("hi".into())], &mut out).unwrap();
    assert_eq!(out, "hi\n");
    assert!(matches!(r, Value::Unit));
}

#[test]
fn console_println_rejects_composite() {
    let mut out = String::new();
    let err = console_println(&[Value::List(vec![].into())], &mut out).unwrap_err();
    assert!(err.contains("cannot print"), "{err}");
}

#[test]
fn php_emission_is_echo_with_newline() {
    let php = (registry()[CONSOLE_PRINTLN].php)(&["$x".to_string()]);
    assert_eq!(php, r#"echo $x, "\n""#);
}

// --- M4 stdlib charter guards (docs/specs/2026-06-27-m4-stdlib-charter.md) ---
// Mechanized Rule 1: module = `Core.<PascalCase>`, function = lowerCamelCase. These lock the
// conventions already shared by every shipped module (regression guards, not new behavior) so a
// future native cannot silently introduce an inconsistent public name.

#[test]
fn charter_module_names_are_core_pascalcase() {
    let pascal = |seg: &str| {
        let mut chars = seg.chars();
        chars.next().is_some_and(|c| c.is_ascii_uppercase())
            && chars.all(|c| c.is_ascii_alphanumeric())
    };
    for n in registry() {
        let rest = n.module.strip_prefix("Core.").unwrap_or_else(|| {
            panic!(
                "module {} must be under the reserved `Core.` root",
                n.module
            )
        });
        // DEC-277: raw-native modules nest one level under `Core.Native.` (e.g.
        // `Core.Native.Database`); everything else stays a single PascalCase leaf.
        let leaf = rest.strip_prefix("Native.").unwrap_or(rest);
        assert!(
            pascal(leaf) && !leaf.contains('.'),
            "module `{}` leaf must be a single PascalCase segment (optionally under `Core.Native.`)",
            n.module
        );
    }
}

#[test]
fn charter_function_names_are_lowercamel() {
    // A curated regression guard: multi-word native names that were mistakenly written
    // all-lowercase and must be camelCased (DEC-196 Q2 fixed `uppercase`/`lowercase`). Note the
    // audit's framing — "catch multi-word-all-lowercase" — is NOT mechanically decidable: an
    // all-lowercase, alphanumeric name is legitimate for genuine single words (`substring`,
    // `capitalize`, `contains`, `reverse`) and indistinguishable from a squashed compound without
    // an English dictionary. So the structural check below stays first-char-lowercase, and this
    // seeded set is what keeps the specific compounds the audit found from silently returning.
    const DISALLOWED_LOWERCASE_COMPOUNDS: &[&str] = &["uppercase", "lowercase"];
    for n in registry() {
        let mut chars = n.name.chars();
        let ok = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && n.name.chars().all(|c| c.is_ascii_alphanumeric());
        assert!(
            ok,
            "native `{}.{}` name must be lowerCamelCase",
            n.module, n.name
        );
        assert!(
            !DISALLOWED_LOWERCASE_COMPOUNDS.contains(&n.name),
            "native `{}.{}` is an all-lowercase compound — camelCase it (Invariant 12, DEC-196 Q2)",
            n.module,
            n.name
        );
    }
}

#[test]
fn import_map_binds_leaf_to_full_path() {
    use crate::token::Span;
    let sp = Span {
        start: 0,
        len: 0,
        line: 1,
        col: 1,
    };
    let items = vec![Item::Import {
        path: vec!["Core".into(), "Output".into()],
        alias: None,
        wildcard: false,
        except: Vec::new(),
        span: sp,
    }];
    let m = import_map(&items);
    assert_eq!(m.get("Output").map(String::as_str), Some("Core.Output"));

    // An alias overrides the bound qualifier (M5 S2c).
    let aliased = vec![Item::Import {
        path: vec!["acme".into(), "util".into()],
        alias: Some("u".into()),
        wildcard: false,
        except: Vec::new(),
        span: sp,
    }];
    let m = import_map(&aliased);
    assert_eq!(m.get("u").map(String::as_str), Some("acme.util"));
    assert!(!m.contains_key("util"), "alias replaces the leaf qualifier");
}

// ── DEC-312: the lift inverse registration ──────────────────────────────────────────────────────

/// A PHP builtin may appear in at most ONE row's `lift_from` — two rows claiming the same builtin
/// would make the lifter's resolution order-dependent. (Collisions found at seeding time — strlen
/// on String+Bytes, count on List/Map/Set — were resolved by keeping the dominant-idiom row.)
#[test]
fn lift_from_builtins_are_unique() {
    let mut seen: HashMap<&str, (&str, &str)> = HashMap::new();
    for n in registry() {
        for b in n.lift_from {
            if let Some((m, f)) = seen.insert(b, (n.module, n.name)) {
                panic!(
                    "builtin `{b}` claimed by both {m}.{f} and {}.{}",
                    n.module, n.name
                );
            }
        }
    }
    // A FLOOR, ratcheted upward as builtins are claimed (58 → 59 when `Core.List.slice` claimed
    // `array_slice`). It only guards against the table silently emptying; `every_registered_builtin_
    // lifts_end_to_end` is what proves each entry actually fires.
    assert!(seen.len() >= 59, "seed tranche present ({})", seen.len());
}

#[test]
fn lift_of_resolves_the_seeded_builtins() {
    let n = lift_of("mb_strlen").expect("mb_strlen registered");
    assert_eq!((n.module, n.name), ("Core.String", "length"));
    let n = lift_of("strtoupper").expect("strtoupper registered");
    assert_eq!((n.module, n.name), ("Core.String", "upperCase"));
    let n = lift_of("sqrt").expect("sqrt registered");
    assert_eq!((n.module, n.name), ("Core.Math", "sqrt"));
    assert!(lift_of("definitely_not_a_builtin").is_none());
    // DEC-545/549 (row 4n): `trim` inverts to `String.trimAscii`, PHP's own default set — NOT to
    // `String.trim`, whose Unicode White_Space set would change the meaning; that one keeps no
    // `lift_from` and erases to its `__phorj_text_trim` helper.
    let n = lift_of("trim").expect("trim registered");
    assert_eq!((n.module, n.name), ("Core.String", "trimAscii"));
    let unicode = &registry()[index_of("Core.String", "trim").expect("String.trim")];
    assert!(unicode.lift_from.is_empty());
}

/// `index_of` answers with one row, so a second row of the same name would never be called.
#[test]
fn no_two_natives_have_one_name() {
    let mut seen = std::collections::HashSet::new();
    let twice: Vec<_> = registry()
        .iter()
        .filter(|n| !seen.insert((n.module, n.name)))
        .map(|n| format!("{}.{}", n.module, n.name))
        .collect();
    assert!(twice.is_empty(), "{twice:?}");
    for (i, n) in registry().iter().enumerate() {
        assert_eq!(index_of(n.module, n.name), Some(i));
    }
}
