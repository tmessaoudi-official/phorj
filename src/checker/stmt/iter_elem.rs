//! DEC-257 / DEC-774: which types a `for`-`in` iterates through the `Core.IteratorModule` pull
//! protocol, the element type, and the checked exceptions the loop must catch or declare.

use super::*;

impl Checker {
    /// Is `name<cargs>` iterable via the pull protocol? Returns the element type plus the throws the
    /// loop site discharges. Three shapes hit: the `Iterator<E>` interface itself (throws nothing);
    /// the `ThrowingIterator<E, X>` interface itself (throws `X`, DEC-774 (a)); and a class DIRECTLY
    /// implementing either (`ClassInfo::iface_args`; the class's own type parameters substitute from
    /// the instance arguments, and the throws are its own `hasNext`/`next` throws, which conformance
    /// keeps within the interface's). Inherited-only implements has no recorded arguments: the caller
    /// falls to the error arm with a targeted hint.
    pub(super) fn iterator_elem(&self, name: &str, cargs: &[Ty]) -> Option<(Ty, Vec<Ty>)> {
        if name == "Iterator" && self.interfaces.contains_key("Iterator") {
            return cargs.first().cloned().map(|e| (e, Vec::new()));
        }
        if name == "ThrowingIterator" && self.interfaces.contains_key("ThrowingIterator") {
            let elem = cargs.first()?.clone();
            return Some((elem, cargs.get(1).cloned().into_iter().collect()));
        }
        let ci = self.classes.get(name)?;
        let args = ci
            .iface_args
            .get("Iterator")
            .or_else(|| ci.iface_args.get("ThrowingIterator"))?;
        let theta = self.class_subst(name, cargs);
        let elem = crate::checker::common::apply_subst(args.first()?, &theta);
        let mut throws: Vec<Ty> = Vec::new();
        for m in ["hasNext", "next"] {
            if let Some(sig) = ci.methods.get(m).and_then(|s| s.first()) {
                for t in &sig.throws {
                    let t = crate::checker::common::apply_subst(t, &theta);
                    if !throws.contains(&t) {
                        throws.push(t);
                    }
                }
            }
        }
        Some((elem, throws))
    }
}
