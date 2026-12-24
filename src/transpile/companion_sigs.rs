//! PHP transpiler — the method signatures of the interface `I<name>` a decomposed class is written with.

use super::parent_forwards::origin_methods;
use super::*;

impl Transpiler {
    /// One signature: method `f` of `owner`, called `name`.
    pub(super) fn emit_companion_sig(&mut self, owner: &str, f: &FunctionDecl, name: &str) {
        let params = self.method_params(Some(owner), f);
        // A static method stays static in the interface: the trait body defines it `static`,
        // and PHP rejects a class whose interface declares it non-static (plan row 4c).
        let stat = if f.modifiers.contains(&Modifier::Static) {
            "static "
        } else {
            ""
        };
        self.line(&format!(
            "public {stat}function {name}({}){};",
            params.join(", "),
            self.method_ret(Some(owner), f)
        ));
    }

    /// The signatures of the methods `c`'s parents say differently. PHP checks each parent interface's
    /// method against the one before it, in the order written, so the wider after the narrower stops
    /// the program; a method `I<name>` says itself is checked against each of them.
    pub(super) fn emit_inherited_sigs(&mut self, c: &ClassDecl, program: &Program) {
        if c.extends.len() < 2 {
            return;
        }
        let origins = self.method_origins(program);
        let own = |name: &str| {
            let is = |m: &ClassMember| matches!(m, ClassMember::Method(f) if f.name == name);
            c.members.iter().any(is)
        };
        for ((class, name), origin) in origins.iter() {
            if *class != c.name || own(name) {
                continue;
            }
            let said: HashSet<&Origin> = c
                .extends
                .iter()
                .filter_map(|p| origins.get(&(p.clone(), name.clone())))
                .collect();
            let members = origin_methods(program, origin);
            let Some(f) = members.first().filter(|_| said.len() > 1) else {
                continue;
            };
            if !f.modifiers.contains(&Modifier::Private) {
                self.emit_companion_sig(&origin.0, f, name);
            }
        }
    }
}
