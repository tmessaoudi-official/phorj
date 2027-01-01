//! What a native asks of its type parameters (DEC-826, DEC-691): the same `(parameter, bound)` pairs a
//! generic declaration carries, read by the checker for every route to a native (qualified, imported,
//! method position, pipe).

/// What a native asks. No declaration can spell these, so a program's own `interface Ordered` never
/// satisfies a native's bound. The two `Key` ones differ in what the refusal names.
pub const ORDERED: &str = "Core.Bound.Ordered";
pub const SET_ELEMENT: &str = "Core.Bound.Key of a set";
pub const MAP_KEY: &str = "Core.Bound.Key of a map";
/// Asks nothing: it names the parameter whose values this native reads out of a map's keys
/// (`checker::key_carry`).
pub const KEY_READ: &str = "Core.Bound.Key read";
/// Asks nothing: it names the parameter whose values this native compares for equality
/// (`checker::equal`).
pub const EQUATED: &str = "Core.Bound.Equal read";

/// The bounds of `module.name`'s type parameters (named as in its registry row); empty for most.
pub fn type_bounds(module: &str, name: &str) -> &'static [(&'static str, &'static str)] {
    match (module, name) {
        ("Core.List", "sort" | "sortDescending" | "min" | "max") => &[("T", ORDERED)],
        ("Core.List", "sortBy" | "minBy" | "maxBy") => &[("K", ORDERED)],
        // Only what BUILDS a set element or a map key: a set or map handed in already holds valid ones.
        ("Core.List", "groupBy") => &[("U", MAP_KEY)],
        ("Core.Set", "of" | "add") => &[("T", SET_ELEMENT)],
        ("Core.Map", "set") => &[("K", MAP_KEY)],
        ("Core.Map", "keys" | "entries") => &[("K", KEY_READ)],
        (
            "Core.List",
            "contains" | "indexOf" | "lastIndexOf" | "unique" | "difference" | "intersection",
        ) => &[("T", EQUATED)],
        ("Core.Map", "containsValue") => &[("V", EQUATED)],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::registry;

    /// Every bound names a type parameter its native's signature really has.
    #[test]
    fn each_bound_names_a_type_parameter_of_its_native() {
        let mut seen = 0;
        for n in registry() {
            for (p, _) in type_bounds(n.module, n.name) {
                let shown = format!("{:?}", n.params);
                assert!(
                    shown.contains(&format!("Param(\"{p}\")")),
                    "{}.{}: {p} not in {shown}",
                    n.module,
                    n.name
                );
                seen += 1;
            }
        }
        assert_eq!(
            seen, 20,
            "a bounded native left the registry or was renamed"
        );
    }
}
