//! PHP transpiler — a class's (or trait's) constructor: promotion, the `\\Exception` feed of an
//! Error subtype, the initializer chain call and the body. Moved out of `classes.rs` by cohesion.

use super::*;
use crate::ast::source_name;

/// The parameter `s` keeps in the instance when it is what `checker/heir_bounds.rs` adds to a generic
/// class's constructor: `this.w = w` for a witness `w`. The field initializers and a parent's
/// constructor may read it, so each constructor assigns these first.
pub(super) fn witness_kept(s: &Stmt) -> Option<&str> {
    use crate::checker::{equal::EQUAL_PREFIX, DUMP_PREFIX, KEY_PREFIX, WITNESS_PREFIX};
    match s {
        Stmt::Assign {
            target: Expr::Member { object, name, .. },
            ..
        } if matches!(**object, Expr::This(_))
            && [DUMP_PREFIX, EQUAL_PREFIX, KEY_PREFIX, WITNESS_PREFIX]
                .iter()
                .any(|w| name.starts_with(w)) =>
        {
            Some(name)
        }
        _ => None,
    }
}

impl Transpiler {
    /// Emit `c`'s constructor member. In trait mode (`as_trait`) only its promoted parameters are
    /// declared, as plain properties; the construction logic lives in the concrete class.
    pub(super) fn emit_member_ctor(
        &mut self,
        c: &ClassDecl,
        modifiers: &[Modifier],
        params: &[CtorParam],
        body: &[Stmt],
        is_error: bool,
        as_trait: bool,
    ) -> Result<(), String> {
        // Batch A: a `private`/`protected constructor` emits the PHP visibility keyword on
        // `__construct` (so PHP enforces it natively, matching the checker). A public/default
        // ctor stays bare (`function __construct`) for byte-identity with prior output.
        let cvis = match vis(modifiers).as_str() {
            "private" => "private ",
            "protected" => "protected ",
            _ => "",
        };
        // M-RT S6c.2b: in a decomposed class's trait, a constructor can't be `__construct`
        // (two trait `__construct`s are a PHP fatal). Emit its promoted params as plain
        // `public` fields (the trait owns the storage); the construction logic moves to the
        // concrete class / multi-parent subclass via `emit_synth_construct`.
        if as_trait {
            for p in params {
                if self.hooked_over(&c.name, &p.name) {
                    continue;
                }
                if is_promoted(&p.modifiers) && is_error && exception_reserved(&p.name) {
                    self.line(&format!("public ${};", p.name));
                } else if is_promoted(&p.modifiers) {
                    self.line(&format!("public {} ${};", self.emit_type(&p.ty), p.name));
                }
            }
            return Ok(());
        }
        // M-faults 2c: a promoted `cause` param of marker-`Error` type on an Error subtype
        // feeds PHP's native exception chain (`$previous`) — recognized by name + type so a
        // mis-typed `cause` stays a plain field. Emitted as `?\Throwable` (the `$previous`
        // type), not the engine `Error` class.
        let is_cause = |p: &CtorParam| {
            is_error
                && !vis(&p.modifiers).is_empty()
                && source_name(&p.name) == "cause"
                && is_error_marker_type(&p.ty)
        };
        // Fork B: the injected `Secret` class's promoted value param is marked
        // `#[\SensitiveParameter]` so PHP redacts it in stack traces (the `K-secrets-type`
        // intent). Keyed by class name — every other class is byte-identical to before.
        let is_secret = c.name == "Secret";
        let unpromoted = self.trait_unpromoted(c, params);
        let ps: Vec<String> = params
            .iter()
            .map(|p| {
                let v = if unpromoted.contains(&p.name) {
                    String::new()
                } else {
                    self.field_vis(&c.name, &p.name, &p.modifiers, false)
                };
                // A promoted param whose name collides with an \Exception property is
                // emitted untyped (PHP rejects a typed redeclaration); a plain param keeps
                // its type (it is not a property).
                let untyped =
                    !v.is_empty() && exception_reserved(&p.name) && self.text_in_error(&c.name);
                let attr = if is_secret && !v.is_empty() {
                    "#[\\SensitiveParameter] "
                } else {
                    ""
                };
                if is_cause(p) {
                    format!("{attr}{v} ?\\Throwable ${}", p.name)
                } else if v.is_empty() {
                    // A default is written at each call. The one a witness has is not: a subclass that
                    // cannot say it leaves it out (`checker/heir_bounds.rs`).
                    let witness = p.name.starts_with("__phorj_") && p.default.is_some();
                    let unsaid = if witness { " = false" } else { "" };
                    format!("{attr}{} ${}{unsaid}", self.emit_type(&p.ty), p.name)
                } else if untyped {
                    format!("{attr}{} ${}", v, p.name)
                } else {
                    format!("{attr}{} {} ${}", v, self.emit_type(&p.ty), p.name)
                }
            })
            .collect();
        // For an Error subtype, feed \Exception's own stores via `parent::__construct`:
        // `$message` (so native `getMessage()` works) and, when a conventional `cause` is
        // promoted, `$cause` as the 3rd `$previous` arg (so `getPrevious()` reports the
        // cause chain idiomatically — interop + the 2c bridge). `$code` is 0 (Phorj has no
        // exception-code surface). Either, both, or neither may be present.
        // Only a `string` message is fed (`\Exception`'s parameter is a string under
        // `strict_types`); a promoted message of another type is put back after the
        // call, which stores its own `""` there.
        let is_string = |t: &Type| matches!(t, Type::Named { name, .. } if name == "string");
        let message = params.iter().find(|p| {
            is_error
                && !vis(&p.modifiers).is_empty()
                && source_name(&p.name) == "message"
                && is_string(&p.ty)
        });
        let message = message.map(|p| format!("${}", p.name));
        let cause = params.iter().find(|p| is_cause(p)).map(|p| &p.name);
        let parent_args = match (message, cause) {
            (message, Some(cause)) => {
                let message = message.unwrap_or_else(|| "\"\"".into());
                Some(format!("{message}, 0, ${cause}"))
            }
            (message, None) => message,
        };
        // Feature B: the chain's initializers run in the ctor prelude (after promotion + any
        // `parent::__construct`, before the body) through the virtual `__phorj_inits`
        // (DEC-575, `init_chain.rs`) — the Rust backends' order.
        let calls_inits = self.inits_needed(&c.name);
        if body.is_empty() && parent_args.is_none() && !calls_inits && unpromoted.is_empty() {
            self.line(&format!(
                "{cvis}function __construct({}) {{}}",
                ps.join(", ")
            ));
        } else {
            self.line(&format!("{cvis}function __construct({}) {{", ps.join(", ")));
            self.indent += 1;
            self.push_scope();
            for p in params {
                self.declare(&p.name);
                self.declare_kind(&p.name, kind_of_type(&p.ty)); // UNTYPED-CHECKED-OPERAND
            }
            for w in body.iter().filter_map(witness_kept) {
                self.line(&format!("$this->{w} = ${w};"));
            }
            for n in &unpromoted {
                self.line(&format!("$this->{n} = ${n};"));
            }
            if let Some(args) = parent_args {
                // Under a throwable Phorj parent, `parent::` is that class's own
                // constructor; `\Exception`'s stores are fed by name instead.
                let error_parent = c.extends.first().is_some_and(|p| self.reaches_error(p));
                let target = if error_parent {
                    "\\Exception"
                } else {
                    "parent"
                };
                self.line(&format!("{target}::__construct({args});"));
                let other_message = is_error
                    && params.iter().any(|p| {
                        !vis(&p.modifiers).is_empty() && p.name == "message" && !is_string(&p.ty)
                    });
                if other_message {
                    self.line("$this->message = $message;");
                }
            }
            self.emit_inits_call(&c.name);
            for s in body.iter().filter(|s| witness_kept(s).is_none()) {
                self.emit_stmt(s)?;
            }
            self.pop_scope();
            self.indent -= 1;
            self.line("}");
        }
        Ok(())
    }
}
