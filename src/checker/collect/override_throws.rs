//! Collection pass — an override may not widen `throws` (OVERRIDE-WIDENS-THROWS, ruled DEC-701 (a)).
//! A call through a base type is checked against the base's declared `throws` only, so an override
//! that declares a checked exception its base method does not let that exception escape every check.

use super::*;

impl Checker {
    /// Whether each overload of `child` declares only exceptions the `parent` overloads it answers best
    /// declare (an exception or one of its subtypes). Reports the first widening per child overload.
    pub(super) fn check_override_throws(
        &mut self,
        name: &str,
        span: Span,
        anc: &str,
        child: &[FnSig],
        parent: &[FnSig],
    ) -> bool {
        let single = child.len() == 1 && parent.len() == 1;
        let mut clean = true;
        for c in child {
            let answered: Vec<&FnSig> = parent
                .iter()
                .filter(|p| {
                    single
                        || self
                            .best_answer(child, p)
                            .is_some_and(|b| std::ptr::eq(b, c))
                })
                .collect();
            for p in answered {
                let Some(e) = c
                    .throws
                    .iter()
                    .find(|e| !p.throws.iter().any(|d| self.ty_assignable(e, d)))
                else {
                    continue;
                };
                clean = false;
                self.err_coded(
                    span,
                    format!(
                        "method `{name}` declares `throws {e}`, but `{anc}`'s `{name}` it overrides \
                         does not; a call through `{anc}` would not account for it"
                    ),
                    "E-OVERRIDE-SIG",
                    Some(if anc == "Iterator" {
                        format!(
                            "implement `ThrowingIterator<T, {e}>` instead of `Iterator<T>`, or catch it inside this `{name}`"
                        )
                    } else {
                        format!(
                            "declare `throws {e}` on `{anc}`'s `{name}` too, or catch it inside this `{name}`"
                        )
                    }),
                );
                break;
            }
        }
        clean
    }
}
