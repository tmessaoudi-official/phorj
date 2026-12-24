//! DEC-857: a trait's method that takes the place of a parent's method answers to that method's `open`,
//! as one written in the class does.

use super::*;
use crate::ast::{ClassDecl, Resolution};
use std::collections::{HashMap, HashSet};

impl Checker {
    /// `method_open` holds the methods classes declare; `refused` the ones already reported.
    pub(super) fn check_trait_replaces_closed(
        &mut self,
        c: &ClassDecl,
        ancestors: &[String],
        method_open: &HashMap<(String, String), bool>,
        refused: &mut HashSet<(String, String)>,
    ) {
        for u in &c.uses {
            let taken: Vec<String> = self
                .parent_origins
                .range((c.name.clone(), String::new())..)
                .take_while(|((class, _), _)| *class == c.name)
                .filter(|(_, (owner, _))| *owner == u.name)
                .map(|((_, name), _)| name.clone())
                .collect();
            for name in taken {
                let closed = ancestors.iter().find_map(|a| {
                    let open = method_open.get(&(a.clone(), name.clone()))?;
                    Some((a, *open))
                });
                let Some((anc, false)) = closed else { continue };
                let private = self
                    .classes
                    .get(anc)
                    .and_then(|i| i.method_vis.get(&name))
                    .is_some_and(|(v, _)| *v == MemberVis::Private);
                if private || self.method_kinds_differ(&name, &c.name, anc) {
                    continue;
                }
                // The clause that gives the trait's method the name, or the class.
                let at = c.resolutions.iter().find_map(|r| match r {
                    Resolution::Use { method, span, .. }
                    | Resolution::Exclude { method, span, .. }
                    | Resolution::Rename {
                        as_name: method,
                        span,
                        ..
                    } if *method == name => Some(*span),
                    _ => None,
                });
                refused.insert((c.name.clone(), name.clone()));
                let keep = format!("keep `{anc}`'s with `use {anc}.{name}`");
                let hint = self.closed_hint(&name, anc, &keep);
                let used = crate::ast::source_text(&u.name);
                self.err_coded(
                    at.unwrap_or(c.span),
                    format!(
                        "`{used}`'s method `{name}` takes the place of `{anc}`'s `{name}`, which is not `open`"
                    ),
                    "E-OVERRIDE-FINAL",
                    Some(hint),
                );
            }
        }
    }
}
