//! The `regex` extension (DEC-273 migration wave): natives + tests colocated per AMENDMENT 2.
//! Registry row: `ext::registry::EXTENSIONS`'s `"regex"` entry; build inclusion = the `regex`
//! Cargo feature.

pub mod engine;
mod memory;
pub mod natives;
pub mod reject;
mod repeat;
pub mod replace;
#[cfg(test)]
mod tests;

mod captures;
#[cfg(test)]
mod tests_captures;
#[cfg(test)]
mod tests_memory;
pub use natives::regex_natives;
