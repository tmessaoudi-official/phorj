//! `impl Checker` — calls cluster (M-Decomp W2), split by call form. See checker/mod.rs
//! for the struct + entry points.

use super::*;

pub(in crate::checker) mod args;
mod concurrency;
mod core;
mod dispatch_intersection;
mod dispatch_named;
mod format;
mod import_hint;
mod invoke;
mod lint;
mod member;
mod methods;
mod named_order;
mod overloads;
mod parent;
mod regex;
mod subst;
mod tuple_field;
mod ufcs;
mod unify;
mod uninferred;
mod variants;
mod visibility;

pub(super) use self::overloads::MethodSig;
use self::ufcs::UfcsNav;
pub(in crate::checker) use self::uninferred::{fill_wildcards, holds_wildcard_arg};
