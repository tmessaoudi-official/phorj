//! The `http_client` extension (DEC-273 wave 3): natives + tests colocated per AMENDMENT 2.
//! Registry row: `ext::registry::EXTENSIONS`; build inclusion = its Cargo feature.

mod chunked;
mod deadline;
mod engine;
mod guard;
mod headers;
pub mod natives;
mod protocol;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_chunked;
#[cfg(test)]
mod tests_deadline;
#[cfg(test)]
mod tests_guard;
#[cfg(test)]
mod tests_headers;
#[cfg(test)]
mod tests_redirect;
#[cfg(test)]
mod tests_url;
mod url;

pub use natives::http_client_natives;
