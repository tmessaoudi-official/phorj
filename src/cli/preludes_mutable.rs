//! `Core.Mutable` (DEC-368) — a box whose contents may change and be shared. A lambda captures its
//! enclosing locals by value, so writing a captured local is refused (DEC-357); a `Mutable<T>` is the
//! value to capture instead when the state really is shared. `mutable` on a binding means the binding
//! may be reassigned; `Mutable<T>` means its `value` may change, seen by every holder of the box.
pub(in crate::cli) const MUTABLE_PRELUDE: &str = r#"
class Mutable<T> {
    constructor(public mutable T value) {}
}
"#;
