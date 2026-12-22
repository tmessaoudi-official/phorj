//! PHP transpiler — interface declarations, and the interfaces a class names itself.

use super::*;

impl Transpiler {
    /// Emit a PHP `interface` (M-RT S2): the name, an optional `extends A, B` clause, and one
    /// abstract method signature per declared method (`public function name(params): ret;`). PHP
    /// interface methods are implicitly public + abstract, so only the signature is emitted.
    pub(super) fn emit_interface(&mut self, i: &crate::ast::InterfaceDecl) -> Result<(), String> {
        let extends = if i.extends.is_empty() {
            String::new()
        } else {
            // The `Error` marker is PHP's `\Throwable` here: `Error` would name the engine class,
            // which no interface may extend (TRANSPILE-ERROR-SUBCLASS).
            let parent = |e: &String| match last_segment(e) {
                "Error" => "\\Throwable".to_string(),
                _ => php_type_ref(e),
            };
            let parents: Vec<String> = i.extends.iter().map(parent).collect();
            format!(" extends {}", parents.join(", "))
        };
        let disp = php_class_name(if self.namespaced {
            last_segment(&i.name)
        } else {
            &i.name
        });
        self.line(&format!("interface {}{} {{", disp, extends));
        self.indent += 1;
        for m in &i.methods {
            let params: Vec<String> = m
                .params
                .iter()
                .map(|p| format!("{} ${}", self.emit_type(&p.ty), p.name))
                .collect();
            self.line(&format!(
                "public function {}({}){};",
                m.name,
                params.join(", "),
                self.ret_suffix(&m.ret)
            ));
        }
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
}

/// The interfaces a class names itself, as PHP references; the `Error` marker has no PHP
/// interface of its own (TRANSPILE-MI-IMPLEMENTS-DROPPED).
pub(super) fn own_interfaces(c: &ClassDecl) -> impl Iterator<Item = String> + '_ {
    c.implements
        .iter()
        .filter(|i| last_segment(i) != "Error")
        .map(|i| php_type_ref(i))
}
