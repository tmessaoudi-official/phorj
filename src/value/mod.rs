//! Runtime values for both backends. The M1 heap is **immutable + acyclic**: no reassignment, no field
//! mutation after construction, a constructor's args fully evaluated before the instance exists (EV-1). So
//! compound objects are *shared* via `Rc`, not deep-cloned (M2 P5a): cloning a `Value` (`Op::GetLocal`, every
//! interpreter var-read) is a refcount bump, and `Drop` reclaims: no cycle can leak, so no tracing collector
//! (M3, when mutation could create cycles). Spec: `docs/specs/2026-06-16-m2-p5-object-model-design.md`.

use crate::green::sched::{ChanId, TaskId};
use crate::phstr::PhStr;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

pub mod alloc;
mod arith;
mod collections;
mod const_fold;
mod copy_count;
mod core_impl;
mod db;
mod decimal;
mod equality;
pub mod faults;
mod fields;
mod free;
mod instance;
mod json;
mod library_class;
mod ordered;
pub(crate) mod place;
mod types;
pub use self::{
    arith::*,
    collections::*,
    const_fold::*,
    copy_count::*,
    core_impl::*,
    db::*,
    decimal::*,
    fields::*,
    instance::*,
    json::*,
    library_class::{
        keep_spare, library_object, library_object_later, library_object_of, spare, Library,
    },
    ordered::*,
    types::*,
};
pub(crate) use library_class::library;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_kernels;
