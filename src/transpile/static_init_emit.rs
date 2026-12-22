//! The generated `__phorj_init_statics()`: every non-literal static initializer, run once before
//! `main` (matching the Rust backends' eager-at-startup evaluation). Shared by the flat emit and
//! the multi-package emit, which defines it in a `namespace Main` block and so names every class
//! fully qualified.

use super::program_emit::class_has_restricted_ctor;
use super::*;

impl Transpiler {
    pub(super) fn emit_init_statics_fn(
        &mut self,
        program: &Program,
        rt_statics: &[(String, String, &Expr)],
        qualify: bool,
    ) -> Result<(), String> {
        self.line("function __phorj_init_statics() {");
        self.indent += 1;
        for (cls, field, e) in rt_statics {
            let v = self.emit_expr(e)?;
            let owner = if qualify {
                php_type_ref(cls)
            } else {
                cls.clone()
            };
            if super::field_inits::static_is_restricted(program, cls, field) {
                // A non-public static is not assignable from this global function: run the whole
                // assignment in the class's scope (row 4c close panel, safety F6).
                self.line(&format!(
                    "(\\Closure::bind(static function () {{ {owner}::${field} = {v}; }}, null, {owner}::class))();"
                ));
            } else if class_has_restricted_ctor(program, cls) || self.has_restricted_method(cls) {
                // Run the initializer in the class's own scope so a `private`/`protected` ctor or
                // method is callable here (the singleton pattern, `static int x = K.seed();`),
                // matching the Phorj backends, which run a static initializer as in-class (Batch A,
                // METHOD-VISIBILITY-PHP).
                self.line(&format!(
                    "{owner}::${field} = (\\Closure::bind(static fn() => {v}, null, {owner}::class))();"
                ));
            } else {
                self.line(&format!("{owner}::${field} = {v};"));
            }
        }
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
}
