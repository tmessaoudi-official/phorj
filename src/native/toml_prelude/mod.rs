//! `Core.Toml` (R9, DEC-709, ruled by DEC-729..736): TOML 1.0 read and write, written in Phorj so the
//! three legs agree by construction. Design: `docs/specs/2026-12-12-toml.md`.
//!
//! Eight fragments, injected in this order as the `srcs` of the `Core.Toml` row; the first carries the
//! imports for all of them:
//! - [`VALUE`]: `TomlError`, `TomlValue`, the `Toml` class, and the two trees the reader builds (the
//!   document's nodes, and the flags that enforce TOML's redefinition rules, as `tomllib` keeps them);
//! - [`READER`]: the statement loop, headers, keys, arrays and inline tables;
//! - [`TEXT`]: basic, literal and multi-line strings and their escapes;
//! - [`SCALAR`]: integers, floats and the four date-time kinds;
//! - [`RENDER`]: `Toml.render`, fresh text, every copied text read back first;
//! - [`SCAN`]: the statements of an original text and the place each names;
//! - [`PATCH`]: `Toml.render(root, original: text)`, the original with only the differences applied;
//! - [`PLACE`]: where that patch writes what the original lacks.
//!
//! The reader is TOTAL: every character is bounds-checked before it is read, so malformed input is a
//! `TomlError` naming the line and column, never a fault. Nesting is bounded at 512 (DEC-739, the
//! bound `Core.Json` uses), so no input reaches a leg's call-stack limit.
mod patch;
mod place;
mod reader;
mod render;
mod scalar;
mod scan;
mod text;
mod value;

pub(crate) use patch::PATCH;
pub(crate) use place::PLACE;
pub(crate) use reader::READER;
pub(crate) use render::RENDER;
pub(crate) use scalar::SCALAR;
pub(crate) use scan::SCAN;
pub(crate) use text::TEXT;
pub(crate) use value::VALUE;
