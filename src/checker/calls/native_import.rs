//! Calls of library functions the checker does more for than typing them, under the module's name
//! (`Regex.compile(p)`) and under a function import (`import Core.Regex.compile;`) alike.

use super::*;

impl Checker {
    /// The type of a call the checker replaces by other code: `Reflection.typeName`, which the static type
    /// of its argument answers, and the codecs `Json.encode` and `Json.decode`. For any other function,
    /// what it needs beside its signature, and `None`.
    pub(super) fn check_expanded_native(
        &mut self,
        module: &str,
        name: &str,
        args: &[crate::ast::Expr],
        tf: &[Ty],
        span: Span,
    ) -> Option<Ty> {
        match (module, name) {
            ("Core.Reflection", "typeName") => Some(self.check_reflect_type_name(args, span)),
            // DEC-760: a compile-time expansion; `decode` takes the type to read.
            ("Core.Json", _) if Self::is_json_codec(name) => {
                Some(self.check_json_codec(name, args, tf, span))
            }
            // DEC-461: a LITERAL regex pattern is validated at check time with the engine that would
            // compile it (`E-REGEX-UNSUPPORTED` / `E-REGEX-INVALID`).
            ("Core.Regex", "compile" | "compileBacktracking") => {
                self.gate_regex_literal(name, args);
                None
            }
            _ => {
                self.require_option_for_result_bridge(module, name, span);
                None
            }
        }
    }

    /// DEC-197: type a bare call to a member-imported module function and record the qualified rewrite
    /// (`printLine(x)` → `Output.printLine(x)`) that every backend already lowers. `module`/`real` come
    /// from the file's imports (built from `index_of` matches, so the native exists). Types via the
    /// SAME [`Self::check_native_call`] the qualified path uses, so arity/generics/defaults/deprecation
    /// warnings are identical. The rewrite REUSES the original call `span` (its `span.start` keys both
    /// the replacement and the reified-operand side-table) so `native(x) + 1` types on the VM exactly as
    /// the interpreter accepts it (Invariant 6/7). Any trailing default omitted by the call (`pending_fill`
    /// set inside `check_native_call`) is folded into the rewritten argument list, so the recorded call is
    /// full-arity — one merged rewrite, never a separate default-fill collision on the same span.
    pub(in crate::checker) fn resolve_bare_fn_import(
        &mut self,
        name: &str,
        module: &str,
        real: &str,
        args: &[crate::ast::Expr],
        tf: &[Ty],
        span: Span,
    ) -> Ty {
        if let Some(ty) = self.check_expanded_native(module, real, args, tf, span) {
            return ty;
        }
        // Member-imported natives carry no ordered type-parameter list (slice-A limitation).
        self.reject_turbofish(tf, name, span);
        // W3-5/DEC-199: a bare member-imported `format(spec, args)` gets `String.format`'s custom
        // validation (`check_string_format`) AND the standard bare→qualified rewrite (so the backends
        // resolve the real native via the `String.` qualifier, like every other bare fn import). The
        // qualified Member-arm path needs no rewrite (the call is already qualified); only the bare path
        // does — hence the rewrite is recorded here, not inside `check_string_format`.
        if module == "Core.String" && real == "format" {
            let ret = self.check_string_format(args, span);
            let qualified = crate::ast::Expr::Call {
                callee: Box::new(crate::ast::Expr::Member {
                    object: Box::new(crate::ast::Expr::Ident(module.to_string(), span)),
                    name: "format".to_string(),
                    safe: false,
                    sep: crate::ast::MemberSep::Dot,
                    span,
                }),
                args: args.to_vec(),
                type_args: Vec::new(),
                span,
            };
            self.ufcs_resolutions.insert(span.start, qualified);
            return ret;
        }
        let idx = crate::native::index_of(module, real)
            .expect("function imports are built from index_of matches");
        let ret = self.check_native_call(idx, args, span);
        let mut full = args.to_vec();
        if let Some(defaults) = self.pending_fill.take() {
            full.extend(defaults);
        }
        let qualified = crate::ast::Expr::Call {
            callee: Box::new(crate::ast::Expr::Member {
                object: Box::new(crate::ast::Expr::Ident(module.to_string(), span)),
                name: real.to_string(),
                safe: false,
                sep: crate::ast::MemberSep::Dot,
                span,
            }),
            args: full,
            type_args: Vec::new(),
            span,
        };
        self.ufcs_resolutions.insert(span.start, qualified);
        ret
    }
}
