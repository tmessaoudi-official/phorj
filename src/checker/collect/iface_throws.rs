//! DEC-774 (a): an interface method may declare `throws`, and a class that implements it may not
//! widen it (`E-OVERRIDE-SIG`): a call through the interface accounts only for what the interface
//! declares, so an implementation that throws more would let a checked exception escape unchecked.

use super::*;

impl Checker {
    /// The signature interface `iface` gives method `m`, its own first, then its parents' (the same
    /// child-wins order as `iface_collect_methods`).
    pub(in crate::checker) fn iface_method_sig(&self, iface: &str, m: &str) -> Option<FnSig> {
        let mut seen = std::collections::BTreeSet::new();
        self.iface_method_sig_in(iface, m, &mut seen)
    }

    fn iface_method_sig_in(
        &self,
        iface: &str,
        m: &str,
        seen: &mut std::collections::BTreeSet<String>,
    ) -> Option<FnSig> {
        if !seen.insert(iface.to_string()) {
            return None;
        }
        let info = self.interfaces.get(iface)?;
        if let Some(sig) = info.methods.get(m) {
            return Some(sig.clone());
        }
        let parents = info.extends.clone();
        parents
            .iter()
            .find_map(|p| self.iface_method_sig_in(p, m, seen))
    }

    /// Refuses a conforming implementation of `iface`'s `mname` whose `throws` is wider than the
    /// interface's, after substituting the class's interface arguments (`theta`).
    pub(in crate::checker) fn check_iface_throws(
        &mut self,
        iface: &str,
        mname: &str,
        have: &[FnSig],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        let Some(mut want) = self.iface_method_sig(iface, mname) else {
            return;
        };
        if !theta.is_empty() {
            want.throws = want
                .throws
                .iter()
                .map(|t| crate::checker::common::apply_subst(t, theta))
                .collect();
        }
        let conforming: Vec<FnSig> = have
            .iter()
            .filter(|h| {
                let p: Vec<Ty> = want
                    .params
                    .iter()
                    .map(|t| crate::checker::common::apply_subst(t, theta))
                    .collect();
                let r = crate::checker::common::apply_subst(&want.ret, theta);
                Self::one_sig_conforms(h, &(p, r))
            })
            .cloned()
            .collect();
        if conforming.is_empty() {
            return;
        }
        self.check_override_throws(mname, span, iface, &conforming, &[want]);
    }
}
