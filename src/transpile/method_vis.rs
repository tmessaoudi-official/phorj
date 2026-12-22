//! PHP transpiler — the visibility keyword a method is emitted with (METHOD-VISIBILITY-PHP).
//!
//! A `private` or `protected` method keeps that keyword in PHP, so PHP code calling the generated
//! classes cannot reach what the checker refuses. PHP refuses an override narrower than the method
//! it overrides (`Access level to Q::w() must be public`), which the checker accepts; such an
//! override is emitted with the overridden method's wider keyword, so the program still runs.
//!
//! A class decomposed for multiple inheritance keeps its methods public: its trait body runs in a
//! child that does not extend it, so PHP would refuse its private and protected methods there.
//! So do the traits such a class composes, and every method carrying an attribute. An `open
//! private` method is emitted `protected`, since PHP's private does not dispatch to an override.

use super::*;

/// Rank of a method's declared visibility: 0 public (or unmarked, or `internal`), 1 protected,
/// 2 private.
fn rank(mods: &[Modifier]) -> u8 {
    // An `open private` method dispatches to a child's override on the native legs; PHP binds a
    // private call to its own class, so it is emitted `protected` (its override follows, below).
    if mods.contains(&Modifier::Private) && !mods.contains(&Modifier::Open) {
        2
    } else if mods.contains(&Modifier::Private) || mods.contains(&Modifier::Protected) {
        1
    } else {
        0
    }
}

impl Transpiler {
    /// Record `owner.name`'s declared visibility; an overload set keeps its widest member.
    pub(super) fn record_method_vis(&mut self, owner: &str, f: &FunctionDecl) {
        // Recorded as EMITTED (an attributed method is public, below), so an override compares
        // against the keyword its parent really carries in PHP.
        let r = if f.attrs.is_empty() {
            rank(&f.modifiers)
        } else {
            0
        };
        self.method_vis
            .entry(owner.to_string())
            .or_default()
            .entry(f.name.clone())
            .and_modify(|v| *v = (*v).min(r))
            .or_insert(r);
    }

    /// Whether `cls` or any type it inherits from declares a `private` or `protected` method, so
    /// code run on its behalf outside its body (a static initializer) needs the class's scope.
    pub(super) fn has_restricted_method(&self, cls: &str) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = vec![cls.to_string()];
        while let Some(t) = stack.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            if self
                .method_vis
                .get(&t)
                .is_some_and(|m| m.values().any(|&r| r > 0))
            {
                return true;
            }
            stack.extend(self.supers_of(&t));
        }
        false
    }

    /// Whether every method of type `t` is emitted public: a class decomposed for multiple
    /// inheritance, or a trait such a class composes (see `method_vis_prefix`).
    fn owner_emits_public(&self, t: &str) -> bool {
        self.decomposed.contains(t) || self.composition.hook_traits.contains(t)
    }

    /// The keyword (with its trailing space, or empty) for method `f` of the type being emitted:
    /// its own visibility, widened to that of any same-named method an ancestor declares
    /// non-private (a private method is not inherited, so it constrains nothing).
    pub(super) fn method_vis_prefix(&self, f: &FunctionDecl) -> &'static str {
        let mut r = rank(&f.modifiers);
        // A class decomposed for multiple inheritance becomes a trait inside a child that does not
        // extend it, so its own `A.u()` or `other.p()` would run from the child's scope, where PHP
        // refuses a private or protected method of `A`: its methods stay public there.
        if self
            .cur_class
            .as_ref()
            .is_some_and(|c| self.owner_emits_public(c))
        {
            r = 0;
        }
        // A method carrying an attribute (`#[ToString]`, `#[Invoke]`, …) is reached by generated
        // code outside its class (the `__toString` delegate, an interpolation lowered at the call
        // site), where PHP refuses a private or protected method: it stays public.
        if !f.attrs.is_empty() {
            r = 0;
        }
        if r > 0 {
            if let Some(owner) = &self.cur_class {
                let mut seen: HashSet<String> = HashSet::new();
                let mut stack: Vec<String> = self.supers_of(owner);
                // A trait's method lands in every class that uses it, where PHP checks it against
                // that class's ancestors: widen it against theirs too.
                stack.extend(self.users_of(owner).iter().flat_map(|u| self.supers_of(u)));
                while let Some(t) = stack.pop() {
                    if !seen.insert(t.clone()) {
                        continue;
                    }
                    if let Some(&a) = self.method_vis.get(&t).and_then(|m| m.get(&f.name)) {
                        // A decomposed (or composed) ancestor's methods are emitted public (above), and its
                        // generated interface lists them, so they constrain like public ones.
                        let a = if self.owner_emits_public(&t) { 0 } else { a };
                        if a < 2 {
                            r = r.min(a);
                        }
                    }
                    stack.extend(self.supers_of(&t));
                }
            }
        }
        match r {
            2 => "private ",
            1 => "protected ",
            _ => "",
        }
    }

    /// A type's direct parents, interfaces and used traits.
    /// The keyword for a `rename P.m as alias` clause of class `cls`: `m`'s own (as emitted by
    /// `P`), widened against any `alias` method `cls`'s ancestors declare non-private, since PHP
    /// checks the alias against them. Always explicit, so the alias never inherits a narrower
    /// keyword from the trait.
    pub(super) fn alias_vis(
        &self,
        cls: &str,
        src: &str,
        method: &str,
        alias: &str,
    ) -> &'static str {
        let own = self
            .method_vis
            .get(src)
            .and_then(|m| m.get(method))
            .copied();
        let mut r = if self.owner_emits_public(src) {
            0
        } else {
            own.unwrap_or(0)
        };
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = self.supers_of(cls);
        while let Some(t) = stack.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            if let Some(&a) = self.method_vis.get(&t).and_then(|m| m.get(alias)) {
                let a = if self.owner_emits_public(&t) { 0 } else { a };
                if a < 2 {
                    r = r.min(a);
                }
            }
            stack.extend(self.supers_of(&t));
        }
        match r {
            2 => "private",
            1 => "protected",
            _ => "public",
        }
    }

    /// The types that list `t` among their direct supertypes (for a trait: the classes using it).
    fn users_of(&self, t: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .class_parents
            .keys()
            .chain(self.method_supers.keys())
            .filter(|u| self.supers_of(u).iter().any(|s| s == t))
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }

    fn supers_of(&self, t: &str) -> Vec<String> {
        let parents = self.class_parents.get(t).into_iter().flatten();
        let others = self.method_supers.get(t).into_iter().flatten();
        parents.chain(others).cloned().collect()
    }
}
