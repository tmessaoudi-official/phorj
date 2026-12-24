//! `impl Checker` — collect cluster (M-Decomp W2), split by declaration family. See
//! checker/mod.rs for the struct + entry points.

use super::*;

mod abstract_traits;
mod class_graph;
mod class_variant;
mod conformance;
mod const_rules;
mod consts;
mod dup_ctor;
mod dup_supertype;
pub(in crate::checker) mod entry;
mod enums;
mod erase;
mod error_message;
mod final_parent;
mod functions;
mod iface_throws;
mod inherit;
mod interfaces;
mod member_rules;
mod override_bounds;
mod override_sigs;
mod override_throws;
mod overrides;
mod settle_clauses;
mod subtyping;
mod throwable;
mod trait_over_closed;
mod types_decls;
