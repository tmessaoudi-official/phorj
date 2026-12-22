//! The `hash` extension (DEC-273 wave 2): natives + tests colocated per AMENDMENT 2.
//! Registry row: `ext::registry::EXTENSIONS`'s `"hash"` entry; build inclusion = the `hash`
//! Cargo feature.

mod digests;
mod mac;
pub mod natives;
#[cfg(test)]
mod tests;

pub(crate) use mac::{HKDF_MAX, PBKDF2_MAX};
pub use natives::hash_natives;
pub(crate) use natives::HKDF_NO_KEY;
