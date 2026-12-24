//! The constants of a class PHP composes from traits.
//!
//! PHP refuses a class that gets a constant from a trait and gives it another value, which a class with
//! several parents may do here (each parent is a trait there). So a trait that such a class composes
//! carries no constant: each class writes out the ones it has.

use super::*;

/// A literal longer than this is written once, however often it is read.
const LONG_CONST: usize = 80;

/// A constant of some class ([`crate::ast::class_const_decls`]).
pub(super) struct ClassConst {
    modifiers: Vec<Modifier>,
    ty: Type,
    init: Option<Expr>,
    origin: String,
}

impl Transpiler {
    pub(super) fn seed_consts(&mut self, program: &Program) {
        self.consts = crate::ast::class_const_decls(program)
            .into_iter()
            .map(|(key, k)| {
                let k = ClassConst {
                    modifiers: k.modifiers.to_vec(),
                    ty: k.ty.clone(),
                    init: k.init.cloned(),
                    origin: k.origin.to_string(),
                };
                (key, k)
            })
            .collect();
    }

    /// Whether `T<name>`, or the user trait `name`, leaves its constants to the classes that compose it.
    pub(super) fn leaves_consts(&self, name: &str) -> bool {
        self.decomposed.contains(name) || self.composition.hook_traits.contains(name)
    }

    /// `ClassName.NAME`, the PHP `ClassName::NAME`, or `None` when it is no constant.
    ///
    /// The body of a class that is a trait in PHP runs in the class that composes it, where a constant that
    /// is not public is out of reach: its value is written instead.
    pub(super) fn const_ref(
        &mut self,
        object: &Expr,
        name: &str,
    ) -> Result<Option<String>, String> {
        let Expr::Ident(cls, _) = object else {
            return Ok(None);
        };
        if self.is_local(cls) {
            return Ok(None);
        }
        let Some(k) = self.consts.get(&(cls.clone(), name.to_string())) else {
            return Ok(None);
        };
        let hidden = ["private", "protected"].contains(&vis(&k.modifiers).as_str());
        if hidden && self.leaves_consts(cls) {
            if let Some(init) = k.init.clone() {
                let text = self.emit_expr(&init)?;
                return Ok(Some(self.written_const(text)));
            }
        }
        Ok(Some(format!(
            "{}::{}",
            php_type_ref(cls),
            php_const_name(name)
        )))
    }

    /// The value `text` of a constant out of reach, at one use of it.
    fn written_const(&mut self, text: String) -> String {
        if text.len() <= LONG_CONST {
            return format!("({text})");
        }
        let known = self.long_consts.iter().position(|t| *t == text);
        let at = known.unwrap_or_else(|| {
            self.long_consts.push(text);
            self.long_consts.len() - 1
        });
        format!("__phorj_const_{at}()")
    }

    /// The functions the long constants are read through.
    pub(super) fn emit_const_helpers(&mut self) {
        for (at, text) in std::mem::take(&mut self.long_consts).iter().enumerate() {
            self.line(&format!(
                "function __phorj_const_{at}() {{ return {text}; }}"
            ));
        }
    }

    /// The constants of `c` no PHP parent or trait gives it: for a class with several parents or one that
    /// is a parent of such a class, all it does not write itself; for any other, those of its traits that
    /// leave them. `own`: its own ones too.
    pub(super) fn emit_composed_consts(&mut self, c: &ClassDecl, own: bool) -> Result<(), String> {
        let composed = c.extends.len() > 1 || self.decomposed.contains(&c.name);
        let mut left: Vec<(String, String, Type, Option<Expr>)> = Vec::new();
        for ((class, name), k) in &self.consts {
            if *class != c.name || (k.origin == c.name && !own) {
                continue;
            }
            let traits = c.uses.iter().any(|u| u.name == k.origin);
            let private = k.modifiers.contains(&Modifier::Private);
            let gone = if composed {
                // A parent's private constant is the parent's alone.
                k.origin == c.name || traits || !private
            } else {
                traits && self.leaves_consts(&k.origin)
            };
            if gone {
                left.push((
                    name.clone(),
                    vis(&k.modifiers),
                    k.ty.clone(),
                    k.init.clone(),
                ));
            }
        }
        left.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, v, ty, init) in left {
            self.const_line(&v, &ty, &name, init.as_ref())?;
        }
        Ok(())
    }

    /// `[vis] const TYPE NAME = <literal>;`, a typed class constant (PHP 8.3).
    pub(super) fn const_line(
        &mut self,
        v: &str,
        ty: &Type,
        name: &str,
        init: Option<&Expr>,
    ) -> Result<(), String> {
        let init_php = match init {
            Some(e) => self.emit_expr(e)?,
            None => "null".to_string(),
        };
        let v = if v.is_empty() { "public" } else { v };
        self.line(&format!(
            "{v} const {} {} = {init_php};",
            self.emit_type(ty),
            php_const_name(name)
        ));
        Ok(())
    }
}
