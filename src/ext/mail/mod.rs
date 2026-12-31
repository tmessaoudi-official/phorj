//! The `mail` extension (DEC-273 wave 3): natives + tests colocated per AMENDMENT 2.
//! Registry row: `ext::registry::EXTENSIONS`; build inclusion = its Cargo feature.

mod build;
mod handles;
mod mime;
pub mod natives;
mod room;
#[cfg(test)]
mod tests;

pub use natives::mail_natives;
