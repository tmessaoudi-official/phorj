//! `impl Checker` — program cluster (M-Decomp W2), split by pass concern. See
//! checker/mod.rs for the struct + entry points.

use super::*;

mod attributes;
mod attributes_deprecated;
mod attributes_invoke;
mod bounds;
mod case_clash;
mod ctor_forward_path;
mod ctor_once;
mod entry_points;
mod imports;
mod init_read_order;
mod module_clash;
mod static_forward;
mod static_inits;
mod totality;
mod type_bodies;
mod void_slots;
mod walk;
mod web_start;
