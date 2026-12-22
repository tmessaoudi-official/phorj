//! Lift an interface (Lane R-5): bodiless methods become bodiless `FunctionDecl`s on a public
//! `InterfaceDecl`; nothing is guessed (a method's `throws` is what its
//! implementations throw: `throws`) — the parser already refused constants and properties.

use super::*;
use crate::ast::InterfaceDecl;

pub(super) fn lift_interface(i: &php::PhpInterface) -> Result<InterfaceDecl, String> {
    let _iface = super::super::throws::enter_class(&i.name);
    let mut methods = Vec::new();
    for m in &i.methods {
        let _decl = super::super::throws::enter_decl(Some(&m.name));
        methods.push(FunctionDecl {
            modifiers: Vec::new(),
            attrs: Vec::new(),
            vis: crate::ast::Visibility::Public,
            name: m.name.clone(),
            type_params: Vec::new(),
            type_param_bounds: Vec::new(),
            params: lift_params(&m.params)?,
            ret: lift_ret(&m.ret, None)?,
            throws: super::super::throws::clause(),
            body: Vec::new(),
            foreign: false,
            generic_ret_from_param: None,
            private_window: None,
            answers: Vec::new(),
            span: SP,
        });
    }
    Ok(InterfaceDecl {
        vis: crate::ast::Visibility::Public,
        name: i.name.clone(),
        type_params: Vec::new(),
        extends: i.extends.clone(),
        methods,
        sealed: false,
        injected: false,
        span: SP,
    })
}
