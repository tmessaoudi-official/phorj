//! PHP transpiler — the visibility a field is emitted with.
//!
//! A class decomposed for multiple inheritance keeps its fields public, like its methods
//! (`method_vis.rs`): its trait body runs in a child that does not extend it, where PHP refuses
//! `other.x` on a private or protected field of the class. The checker enforces what was declared.

use super::*;

impl Transpiler {
    /// The keyword of `owner`'s field `name`, or empty when `mods` declare none.
    pub(super) fn field_vis(
        &self,
        owner: &str,
        name: &str,
        mods: &[Modifier],
        as_trait: bool,
    ) -> String {
        let v = vis(mods);
        let restricted = !v.is_empty() && v != "public";
        let private = mods.contains(&Modifier::Private);
        // PHP refuses a field narrower than the one it declares again; a private one it does not see.
        let public = as_trait
            || self.owner_emits_public(owner)
            || !private && self.public_above(owner, name);
        if restricted && public {
            "public".to_string()
        } else {
            self.error_field_vis(owner, name, v)
        }
    }

    /// Whether a type `owner` inherits from emits its own `name` public whatever it declares.
    fn public_above(&self, owner: &str, name: &str) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = self.supers_of(owner);
        stack.extend(self.users_of(owner).iter().flat_map(|u| self.supers_of(u)));
        while let Some(t) = stack.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            let declares = self.class_field_kinds.get(&t);
            if self.owner_emits_public(&t) && declares.is_some_and(|m| m.contains_key(name)) {
                return true;
            }
            stack.extend(self.supers_of(&t));
        }
        false
    }
}
