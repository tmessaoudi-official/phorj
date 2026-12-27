//! What an import path names in the library, asked before the preludes are in the program.

use super::prelude_spans::lex_parse_injected;
use super::preludes::{imports_module_or_member, VirtualModule, CORE_MODULES};
use crate::ast::{Item, Program};
use crate::types::Ty;
use std::collections::HashSet;
use std::sync::OnceLock;

/// Whether an enum `enum_name` of the preludes declares `variant`: what a member import names before the
/// preludes are in the program.
pub(crate) fn is_library_variant(enum_name: &str, variant: &str) -> bool {
    static SET: OnceLock<HashSet<(String, String)>> = OnceLock::new();
    let all = SET.get_or_init(|| {
        let srcs = CORE_MODULES.iter().flat_map(|m| m.srcs);
        // Every prelude source parses (`every_registry_prelude_fragment_parses`).
        let items = srcs.filter_map(|src| Some(lex_parse_injected(src, 0).ok()?.items));
        items
            .flatten()
            .filter_map(|it| match it {
                Item::Enum(e) => Some(e),
                _ => None,
            })
            .flat_map(|e| {
                let of = e.name;
                e.variants.into_iter().map(move |v| (of.clone(), v.name))
            })
            .collect()
    });
    all.contains(&(enum_name.to_string(), variant.to_string()))
}

/// Whether `path` is a module of the library.
pub(crate) fn is_library_module(path: &[String]) -> bool {
    let name = path.join(".");
    crate::native::registry().iter().any(|n| n.module == name)
        || matches!(name.as_str(), "Core.Assert" | "Core.Abort")
        || CORE_MODULES.iter().any(|m| path.iter().eq(m.module))
}

/// Whether an import of `p` asks for the prelude of `m`: one of the module, of one of its types, or of
/// a function that takes or gives a type (`import Core.Regex.compile;`, not `Core.Regex.quoteMeta`).
pub(super) fn is_gated_in(p: &Program, m: &VirtualModule) -> bool {
    let is_module = |path: &[String]| path.iter().eq(m.module);
    let is_type = |ty: &Ty| matches!(ty, Ty::Named(..));
    let names_function = |path: &[String]| {
        path.split_last().is_some_and(|(leaf, module)| {
            let i = is_module(module).then(|| crate::native::index_of(&module.join("."), leaf));
            i.flatten().is_some_and(|i| {
                let f = &crate::native::registry()[i];
                f.ret.any(&is_type) || f.params.iter().any(|p| p.any(&is_type))
            })
        })
    };
    m.member_gated && imports_module_or_member(p, m.module)
        || p.items.iter().any(
            |it| matches!(it, Item::Import { path, .. } if is_module(path) || names_function(path)),
        )
}
