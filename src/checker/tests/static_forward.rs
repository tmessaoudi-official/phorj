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
        // A trait's statics run before the using class's own (row 4c).
        "trait T { static int s = seed() + 1; } class U { use T; static int own = U.s + 1; }",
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
fn a_trait_initializer_is_reported_once_for_all_its_users() {
    let src = format!(
        "{SEED}trait T {{ static int s = A.x; }} class U {{ use T; }} class V {{ use T; }} \
         class A {{ static int x = seed(); }}"
    );
    assert_eq!(forward_refs(&src), 1, "{:?}", errors_of(&src));
}
