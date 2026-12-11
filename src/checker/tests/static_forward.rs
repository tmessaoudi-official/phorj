//! STATIC-INIT-CROSS-CLASS-ORDER: a static initializer runs once before `main`, in the order
//! `ast::static_runtime_inits` lists (class by class in program order; a class's traits' statics, then
//! its own in declaration order). A direct read of a static whose initializer has not run yet checked
//! clean and then read the placeholder: both native legs printed `unit` while PHP faulted. A read of an
//! earlier sibling is allowed and a forward one is an error (the static half of
//! `E-FIELD-INIT-FORWARD-REF`).

use super::support::*;

fn forward_refs(src: &str) -> usize {
    errors_of(src)
        .iter()
        .filter(|d| d.code == Some("E-FIELD-INIT-FORWARD-REF"))
        .count()
}

const SEED: &str = "function seed(): int { return 40; } ";

#[test]
fn a_static_reading_a_later_static_is_rejected() {
    for body in [
        // Another class declared later (the shard's repro).
        "class B { static int y = A.x + 1; } class A { static int x = seed(); }",
        // A plain read: both native legs used to print `unit`.
        "class B { static int y = A.x; } class A { static int x = seed(); }",
        "class B { static string y = \"{A.x}\"; } class A { static int x = seed(); }",
        // A later sibling in the same class.
        "class A { static int a = A.b + 1; static int b = seed(); }",
        // Its own slot.
        "class A { static int a = A.a + seed(); }",
        // An inherited slot whose owner runs later.
        "class B { static int y = C.x; } open class A { static int x = seed(); } \
         class C extends A {}",
        // Inside a call argument and a construction argument.
        "function id(int v): int { return v; } \
         class B { static int y = id(A.x); } class A { static int x = seed(); }",
        "class Box { public int v; constructor(int v) { this.v = v; } } \
         class B { static Box y = new Box(A.x); } class A { static int x = seed(); }",
        // A non-literal list is set by its initializer, not at load.
        "class B { static List<int> y = A.x; } class A { static List<int> x = [1, 2]; }",
        // On a path that never runs: it printed `1` on every leg before, and is refused now.
        // Whether it should be is PENDING DEC-693 (c).
        "class B { static int y = if (false) { A.x } else { 1 }; } class A { static int x = seed(); }",
    ] {
        let src = format!("{SEED}{body}");
        assert_eq!(forward_refs(&src), 1, "{body}");
    }
}

#[test]
fn a_static_reading_an_available_static_is_accepted() {
    for body in [
        // An earlier sibling.
        "class A { static int a = seed(); static int b = A.a + 1; }",
        // An earlier class.
        "class A { static int x = seed(); } class B { static int y = A.x + 1; }",
        // A literal static is seeded at load, so it is set before any initializer runs.
        "class B { static int y = A.x + 1; } class A { static int x = 2; }",
        "class B { static int y = A.x + 1; } class A { static int x = -1; }",
        "class B { static int? y = A.x; } class A { static int? x = null; }",
        "class B { static string y = A.x; } class A { static string x = \"s\"; }",
        // A trait's statics run before the using class's own (row 4c).
        "trait T { static int s = seed() + 1; } class U { use T; static int own = U.s + 1; }",
        // The two hints for traits, followed: use the read trait first, or declare it first.
        "trait T1 { static int s = U.t + 1; } trait T2 { static int t = seed(); } \
         class U { use T2; use T1; }",
        "trait T { static int b = seed(); static int a = U.b + 2; } class U { use T; }",
        // A lambda body does not run while the initializer runs unless it is called: a read
        // there is left to the runtime.
        "class B { static () => int y = function() => A.x; } \
         class A { static int x = seed(); }",
    ] {
        let src = format!("{SEED}{body}");
        assert_eq!(forward_refs(&src), 0, "{body}: {:?}", errors_of(&src));
    }
}

#[test]
fn a_stored_lambda_that_reads_a_later_static_checks_clean_and_is_called_after_the_inits() {
    // The lambda body runs when `main` calls it, after every initializer: nothing to report.
    let src = format!(
        "{SEED}class B {{ static () => int y = function() => A.x; }} \
         class A {{ static int x = seed(); }} \
         function main(): int {{ var f = B.y; return f(); }}"
    );
    assert!(errors_of(&src).is_empty(), "{:?}", errors_of(&src));
}

#[test]
fn a_trait_initializer_is_reported_once_for_all_its_users() {
    let src = format!(
        "{SEED}trait T {{ static int s = A.x; }} class U {{ use T; }} class V {{ use T; }} \
         class A {{ static int x = seed(); }}"
    );
    assert_eq!(forward_refs(&src), 1, "{:?}", errors_of(&src));
}

#[test]
fn the_front_end_reports_it_with_a_hint_that_can_be_followed() {
    let hint_of = |body: &str| {
        let src = format!("{SEED}{body} function main(): void {{}}");
        let d = crate::cli::front_end_diagnostics(&prog(&src));
        let f: Vec<_> = d
            .iter()
            .filter(|d| d.code == Some("E-FIELD-INIT-FORWARD-REF"))
            .collect();
        assert_eq!(f.len(), 1, "{body}: {d:?}");
        f[0].hint.clone().unwrap_or_default()
    };
    let cross = hint_of("class B { static int y = A.x; } class A { static int x = seed(); }");
    assert!(cross.contains("declare `A` before `B`"), "{cross}");
    let sibling = hint_of("class A { static int a = A.b; static int b = seed(); }");
    assert!(sibling.contains("declare `b` before `a`"), "{sibling}");
    let own = hint_of("class A { static int a = A.a + seed(); }");
    assert!(own.contains("its own value"), "{own}");
    // A trait's statics run first, so "declare it before" cannot be followed there.
    let trait_reads_user =
        hint_of("trait T { static int s = U.x; } class U { use T; static int x = seed(); }");
    assert!(
        trait_reads_user.contains("set before the class's own"),
        "{trait_reads_user}"
    );
    assert!(!trait_reads_user.contains("declare"), "{trait_reads_user}");
    // Both statics come from used traits: the class's own are not involved, the `use` order is.
    let trait_reads_trait = hint_of(
        "trait T1 { static int s = U.t; } trait T2 { static int t = seed(); } \
         class U { use T1; use T2; }",
    );
    assert!(
        trait_reads_trait.contains("in the order the class uses them"),
        "{trait_reads_trait}"
    );
    assert!(
        !trait_reads_trait.contains("class's own"),
        "{trait_reads_trait}"
    );
    let in_one_trait =
        hint_of("trait T { static int a = U.b + 2; static int b = seed(); } class U { use T; }");
    assert!(
        in_one_trait.contains("`b` is set after `a`"),
        "{in_one_trait}"
    );
    // No hint sends the read into a function: that read is not checked; it faults at run time.
    for h in [
        &cross,
        &sibling,
        &own,
        &trait_reads_user,
        &trait_reads_trait,
        &in_one_trait,
    ] {
        assert!(!h.contains("function"), "{h}");
    }
}
