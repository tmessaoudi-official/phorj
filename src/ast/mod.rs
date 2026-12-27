//! Abstract syntax tree: the parser's output and the shared input to every backend (checker,
//! tree-walking interpreter, bytecode compiler, PHP transpiler). Nodes are **untyped** — the
//! checker validates without annotating, so each backend re-derives the types it needs (see
//! `compiler::CTy`). `token::Span` is carried on nodes for diagnostics.

use crate::token::Span;

// AST analyses live in sibling files (M-Decomp W3.3); re-exported so callers keep
// using `crate::ast::{free_vars, class_implements, ...}` unchanged.
mod call_key;
mod class_consts;
mod class_hierarchy;
mod class_layout;
mod compound_place;
mod ctor_guard;
mod entry;
mod field_init_plan;
mod field_inits;
mod file_windows;
mod item_meta;
mod member_names;
mod member_origins;
mod named_order;
mod own_attributes;
mod private_name;
#[macro_use]
mod leaves;
mod lower_using;
mod spawn_call;
mod static_owners;
mod subexprs;
mod walk;
#[cfg(test)]
#[path = "walk_tests.rs"]
mod walk_tests;
pub use call_key::*;
pub use class_consts::*;
pub use class_hierarchy::*;
pub use class_layout::*;
pub use compound_place::*;
pub use ctor_guard::*;
pub use entry::*;
pub use field_init_plan::*;
pub use field_inits::*;
pub use file_windows::*;
pub use item_meta::*;
pub use lower_using::*;
pub(crate) use member_names::*;
pub use member_origins::*;
pub use named_order::*;
pub use own_attributes::*;
pub use private_name::*;
pub use spawn_call::*;
pub use static_owners::*;
pub use subexprs::*;
pub use walk::*;

/// Type annotations (e.g. `int`, `List<Shape>`, `T?`).
mod decls;
mod exprs;
mod stmts;
mod tuple_labels;
mod types_core;
pub use decls::*;
pub use exprs::*;
pub use stmts::*;
pub use tuple_labels::*;
pub use types_core::*;

#[cfg(test)]
mod tests;
