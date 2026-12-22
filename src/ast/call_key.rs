//! The name a call uses when the checker chose one overload for it (DEC-824): the method or function
//! name, `#`, and the parameter types of the chosen declaration (`m#(Animal)`). `#` cannot stand in
//! a source name. A call on an interface-typed value carries `@` before the types: on PHP the object
//! may be a hand-written class that knows the plain name only.

const MARK: char = '#';

/// `name` with the key `key`.
pub fn keyed_name(name: &str, key: &str) -> String {
    format!("{name}{MARK}{key}")
}

/// The plain name and the key of a keyed name.
pub fn split_key(name: &str) -> (&str, Option<&str>) {
    match name.split_once(MARK) {
        Some((n, key)) => (n, Some(key)),
        None => (name, None),
    }
}

/// The key of a call on an interface-typed value.
pub fn iface_key(key: &str) -> String {
    format!("@{key}")
}

/// Whether `key` is one of [`iface_key`]'s.
pub fn is_iface_key(key: &str) -> bool {
    key.starts_with('@')
}
