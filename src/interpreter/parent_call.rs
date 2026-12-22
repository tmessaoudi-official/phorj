//! Tree-walking interpreter — `parent.m(…)`, and the body a keyed call names.

use super::*;

impl<'c> Interp<'c> {
    /// `parent.m(args)` / `parent(A).m(args)` — super/parent dispatch (M-RT super/parent). Resolves the
    /// concrete `(declaring_class, method)` via the shared `ast::resolve_parent_method` against the
    /// **lexical** class of the currently-running body (`cur_class`), then runs that method's body
    /// **non-virtually** on the current receiver (`this`) — so an override calling `parent.m()` reaches
    /// the version it shadows, not itself. The compiler bakes the same target, so `interp ≡ VM`.
    pub(super) fn eval_parent_call(
        &mut self,
        ancestor: Option<&str>,
        method: &str,
        args: Vec<Value>,
    ) -> R<Value> {
        let lexical = match &self.cur_class {
            Some(c) => c.clone(),
            None => return rt("`parent` used outside a method"),
        };
        let recv = match &self.this {
            Some(v) => v.clone(),
            None => return rt("`parent` has no receiver"),
        };
        if crate::ast::split_key(method).1.is_some() {
            let own: Vec<String> = match ancestor {
                Some(a) => vec![a.to_string()],
                None => self
                    .parent_parents
                    .get(&lexical)
                    .cloned()
                    .unwrap_or_default(),
            };
            let chosen = own
                .into_iter()
                .find_map(|p| self.answers.get(&(p, method.to_string())).cloned());
            return match chosen {
                Some(body) => self.run_answer(&body, &body.0, args, Some(recv)),
                None => rt(format!("cannot resolve `parent.{method}()` in `{lexical}`")),
            };
        }
        // Resolution always succeeds on a checked program (the checker reports every `E-PARENT-*`).
        let (decl, m) = match crate::ast::resolve_parent_method(
            &self.parent_parents,
            &self.parent_mro,
            &self.method_origins,
            &lexical,
            ancestor,
            method,
        ) {
            Ok(t) => t,
            Err(_) => return rt(format!("cannot resolve `parent.{method}()` in `{lexical}`")),
        };
        let candidates: Vec<FunctionDecl> = self
            .classes
            .get(&decl)
            .map(|class| {
                class
                    .members
                    .iter()
                    .filter_map(|mem| match mem {
                        ClassMember::Method(f) if f.name == m => Some(f.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let f = match candidates.len() {
            0 => return rt(format!("no method `{m}` on `{decl}`")),
            1 => candidates[0].clone(),
            _ => {
                let kinds: Vec<Vec<crate::dispatch::ParamKind>> = candidates
                    .iter()
                    .map(|f| {
                        f.params
                            .iter()
                            .map(|p| crate::dispatch::param_kind(&p.ty))
                            .collect()
                    })
                    .collect();
                match crate::dispatch::select_overload(&kinds, &args, &self.class_implements) {
                    Ok(i) => candidates[i].clone(),
                    Err(_) => return rt(format!("ambiguous overloaded call to `{m}`")),
                }
            }
        };
        let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
        let mname = format!("{decl}::{m}");
        self.run_call(
            &mname,
            &names,
            &f.body,
            args,
            Some(recv),
            Some(&decl),
            false,
        )
    }

    /// Run the body a keyed call names (DEC-824); `class` is the one a trace shows.
    pub(super) fn run_answer(
        &mut self,
        body: &Rc<(String, FunctionDecl)>,
        class: &str,
        args: Vec<Value>,
        recv: Option<Value>,
    ) -> R<Value> {
        let (holder, f) = &**body;
        if args.len() != f.params.len() {
            return rt(format!(
                "method `{}` expects {} args, got {}",
                f.name,
                f.params.len(),
                args.len()
            ));
        }
        let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
        let mname = format!("{class}::{}", f.name);
        self.run_call(&mname, &names, &f.body, args, recv, Some(holder), false)
    }
}
