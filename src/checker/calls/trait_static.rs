//! `E-TRAIT-STATIC` (DEC-612): a trait's static belongs to each class that uses the trait. Inside the
//! trait's own body `T.s` is the using class's copy (`private_names` writes it so); anywhere else the
//! name says no class, so it is refused.

use super::select::Pick;
use super::*;

impl Checker {
    /// Refuse `cls.name` when `cls` is a trait and the code is not that trait's own body.
    pub(in crate::checker) fn refuse_trait_static(&mut self, cls: &str, name: &str, span: Span) {
        if !self.traits.contains(cls) || self.cur_class.as_deref() == Some(cls) {
            return;
        }
        let users = self.trait_users.get(cls).map_or(&[][..], Vec::as_slice);
        let hint = match users.iter().min() {
            Some(user) => format!("name a class that uses `{cls}`: `{user}.{name}`"),
            None => format!("use `{cls}` in a class, then name that class"),
        };
        self.err_coded(
            span,
            format!(
                "`{name}` is a static of the trait `{cls}`: every class that uses `{cls}` has its own"
            ),
            "E-TRAIT-STATIC",
            Some(hint),
        );
    }

    /// The declaration a static call `T.name(…)` in trait `T`'s body runs in each class that uses `T`:
    /// the one the class's own table picks for the chosen signature.
    pub(super) fn answer_trait_static(&mut self, sig: &MethodSig, name: &str, called: &str) {
        let users = self.trait_users.get(&sig.on).cloned().unwrap_or_default();
        for user in users {
            let set = self.classes.get(&user).and_then(|i| i.methods.get(name));
            let set = set.cloned().unwrap_or_default();
            let params: Vec<&[Ty]> = set.iter().map(|s| s.params.as_slice()).collect();
            if let Pick::One(i) = self.pick_member(&params, &sig.declared) {
                if let Some(decl) = set[i].decl.clone() {
                    self.answers.insert((user, called.to_string()), decl);
                }
            }
        }
    }
}
