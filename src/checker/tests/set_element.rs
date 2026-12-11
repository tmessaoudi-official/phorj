//! SET-ELEMENT-KIND (DEC-606 (a), ruled 2026-12-08): a `Set<T>` holds only `int`, `bool` or `string`
//! (the native set's hashable subset, as `E-MAP-KEY` is for a map key). A `Set<decimal>` used to
//! check clean and then fault on the VM and the tree-walker while PHP printed a count; now the checker
//! rejects it, written or inferred, with `E-SET-ELEMENT`.

use super::support::*;

fn has_set_element(src: &str) -> bool {
    errors_of(src)
        .iter()
        .any(|d| d.code == Some("E-SET-ELEMENT"))
}

#[test]
fn a_written_set_of_an_unhashable_kind_is_rejected() {
    for t in [
        "decimal",
        "float",
        "int?",
        "List<int>",
        "Map<string, int>",
        "Set<int>",
        // A union of key kinds stays rejected: the ruling's predicate is the bare kind, as for a
        // map key, and the legs split on one (`[1, "1"]`: 2 natively, 1 on PHP). PENDING DEC-692.
        "int|string",
        "bool|int",
    ] {
        let src = format!("import Core.Set; function f(Set<{t}> s): int {{ return 0; }}");
        assert!(has_set_element(&src), "Set<{t}> must be E-SET-ELEMENT");
    }
    let cls = "class Pt { constructor(public int x) {} } \
               import Core.Set; function f(Set<Pt> s): int { return 0; }";
    assert!(has_set_element(cls), "Set<Pt> must be E-SET-ELEMENT");
}

#[test]
fn an_inferred_set_of_an_unhashable_kind_is_rejected() {
    // The ruling's own program: no `Set<…>` is written, `Set.of` infers `Set<decimal>`.
    let src = "import Core.Set; function main(): void { int n = Set.size(Set.of([1.5d, 1.50d])); }";
    assert!(has_set_element(src), "{:?}", errors_of(src));
    // Through a user generic function whose result is `Set<T>`.
    let generic = "import Core.Set; \
                   function mk<T>(List<T> xs): Set<T> { return Set.of(xs); } \
                   function main(): void { int n = Set.size(mk([1.5, 2.5])); }";
    assert!(has_set_element(generic), "{:?}", errors_of(generic));
    // A union element inferred from a typed list.
    let union = "import Core.Set; \
                 function main(): void { List<int|string> xs = [1, \"1\"]; int n = Set.size(Set.of(xs)); }";
    assert!(has_set_element(union), "{:?}", errors_of(union));
}

#[test]
fn a_set_reached_through_a_pipe_or_a_generic_field_is_rejected() {
    // A pipe: `rewrite_pipe` lowers it to calls before the checker runs (the front end the CLI and
    // the LSP share), so the middle stage is a `Call` typed `Set<decimal>`.
    let pipe = "import Core.Set; \
                function main(): void { int n = [1.5d, 1.50d] |> Set.of(%) |> Set.size(%); }";
    let d = crate::cli::front_end_diagnostics(&prog(pipe));
    assert!(d.iter().any(|d| d.code == Some("E-SET-ELEMENT")), "{d:?}");
    // A field read: `new W(...)` is `W<decimal>`, whose `Set<T>` field reads as `Set<decimal>`.
    let member = "import Core.Set; \
                  class W<T> { public Set<T> s; constructor(List<T> xs) { this.s = Set.of(xs); } } \
                  function main(): void { var w = new W([1.5d]); int n = Set.size(w.s); }";
    assert!(has_set_element(member), "{:?}", errors_of(member));
}

#[test]
fn a_set_of_int_bool_or_string_and_a_generic_set_check_clean() {
    for t in ["int", "bool", "string"] {
        let src = format!("import Core.Set; function f(Set<{t}> s): int {{ return Set.size(s); }}");
        let e = errors_of(&src);
        assert!(e.is_empty(), "Set<{t}> must check clean, got {e:?}");
    }
    let generic = "import Core.Set; \
                   function mk<T>(List<T> xs): Set<T> { return Set.of(xs); } \
                   function main(): void { int n = Set.size(mk([1, 2, 2])); }";
    let e = errors_of(generic);
    assert!(
        e.is_empty(),
        "a generic Set<T> instantiated at int must check clean, got {e:?}"
    );
}
