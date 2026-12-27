//! `String.slice(…)` with `import Core.String;` in place and no such function in the module: the report
//! names the function, not the import (NATIVE-UNKNOWN-MEMBER-BLAMES-MODULE).

use super::*;

impl Checker {
    /// Report the call `q.name(…)` when `q` is an imported module without a function `name`.
    pub(in crate::checker) fn unknown_native(
        &mut self,
        q: &str,
        name: &str,
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Option<Ty> {
        let is_type = self.classes.contains_key(q)
            || self.enums.contains_key(q)
            || self.interfaces.contains_key(q);
        if is_type || self.lookup_binding(q).is_some() {
            return None;
        }
        let module = self.imports.module(q, span)?.to_string();
        let mut names: Vec<String> = crate::native::registry()
            .iter()
            .filter(|n| n.module == module)
            .map(|n| n.name.to_string())
            .collect();
        if names.is_empty() {
            // A package of the program: its functions carry its name.
            let package = format!("{}\\", module.replace('.', "\\"));
            let own = self.funcs.keys().filter_map(|k| k.strip_prefix(&package));
            names.extend(own.filter(|n| !n.contains('\\')).map(str::to_string));
        }
        if names.is_empty() {
            return None;
        }
        names.sort();
        for a in args {
            self.check_expr(a);
        }
        let hint = match self.nearest_name(name, &names) {
            Some(near) => format!("did you mean `{q}.{near}`?"),
            None => format!("`{module}` has: {}", names.join(", ")),
        };
        Some(self.err_coded(
            span,
            format!("`{module}` has no function `{name}`"),
            "E-UNKNOWN-IDENT",
            Some(hint),
        ))
    }
}
