//! `impl Checker` — expr cluster (M-Decomp W2), split by expression family.

use super::*;

mod bare_field;
mod core;
mod empty_null;
mod instanceof;
mod lambda;
mod literals;
mod operators;
mod ordering;
mod templates;
mod throw_expr;
mod tuple_literal;
