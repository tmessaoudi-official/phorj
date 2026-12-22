//! Which declaration a name means where it is used, once a private name may be an internal one.

use super::*;

/// What a use names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::checker) enum MemberKind {
    Field,
    Static,
    Method,
}

impl Checker {
    /// The key of `name` in the tables of class `cls`, for a use inside the class being checked: the
    /// nearest declaration at or above `cls` this class may see. Its own private member answers on a
    /// value of its own type, and on a subclass's unless the subclass shows a member of that name.
    /// With no visible answer the key is a private one, and the visibility check refuses it.
    /// `span` is the use, so the tree can take the same name after the check.
    pub(in crate::checker) fn member_key(
        &mut self,
        kind: MemberKind,
        cls: &str,
        name: &str,
        span: Span,
    ) -> String {
        let Some(info) = self.classes.get(cls) else {
            return name.to_string();
        };
        if !self.private_names {
            return name.to_string();
        }
        let has = |n: &str| match kind {
            MemberKind::Field => info.fields.contains_key(n) || info.hooks.contains_key(n),
            MemberKind::Static => info.statics.contains_key(n),
            MemberKind::Method => info.methods.contains_key(n),
        };
        if self.cur_class.as_deref() == Some(cls) && self.traits.contains(cls) && has(name) {
            self.trait_uses.insert((span.start, name.to_string()));
        }
        let vis = |n: &str| match kind {
            MemberKind::Field => info.field_vis.get(n),
            MemberKind::Static => info.static_vis.get(n),
            MemberKind::Method => info.method_vis.get(n),
        };
        let shown = has(name) && vis(name).is_none_or(|(v, owner)| self.sees(*v, owner));
        let own = self
            .cur_class
            .as_ref()
            .map(|c| private_name(name, c))
            .filter(|n| has(n));
        let key = match own {
            Some(own) if self.cur_class.as_deref() == Some(cls) || !shown => own,
            _ if has(name) => return name.to_string(),
            _ => {
                let mut hidden: Vec<&String> = match kind {
                    MemberKind::Field => info.fields.keys().collect(),
                    MemberKind::Static => info.statics.keys().collect(),
                    MemberKind::Method => info.methods.keys().collect(),
                };
                hidden.retain(|k| *k != name && source_name(k) == name);
                // The class's own one is what the reader meets first.
                let own = private_name(name, cls);
                match hidden.into_iter().min_by_key(|k| (**k != own, *k)) {
                    Some(k) => k.clone(),
                    None => return name.to_string(),
                }
            }
        };
        self.private_uses
            .insert((span.start, name.to_string()), key.clone());
        key
    }

    /// Whether a member of visibility `vis` that `owner` holds may be used in the code being checked.
    pub(in crate::checker) fn sees(&self, vis: MemberVis, owner: &str) -> bool {
        let cur = self.cur_class.as_deref();
        match vis {
            MemberVis::Public => true,
            MemberVis::Internal => self.internal_member_visible(owner),
            MemberVis::Private => cur == Some(owner),
            MemberVis::Protected => cur.is_some_and(|c| self.is_subtype(c, owner)),
        }
    }

    /// Whether `t` is a trait copy: its bodies were checked where the trait is written.
    pub(in crate::checker) fn is_trait_copy(t: &str) -> bool {
        trait_copy_source(t).is_some()
    }

    /// Messages show what the user wrote, once: a trait copy repeats its trait's.
    pub(in crate::checker) fn show_source_names(&mut self) {
        if !self.private_names {
            return;
        }
        for list in [&mut self.errors, &mut self.warnings] {
            let mut seen = std::collections::HashSet::new();
            list.retain_mut(|d| {
                d.message = crate::ast::source_text(&d.message);
                d.hint = d.hint.as_deref().map(crate::ast::source_text);
                seen.insert((d.line, d.col, d.code, d.message.clone()))
            });
        }
    }
}
