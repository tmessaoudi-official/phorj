//! `Core.IteratorModule` (DEC-257, DEC-774) — the pull-iteration protocol interfaces. Implementors
//! become foreach-able (the checker desugars `for … in it` to a hasNext/next while-pull); the
//! contract for `next()` past exhaustion is a fault ("iterator exhausted") — foreach never triggers it.
//!
//! `Iterator<T>` throws nothing. A source whose reads can fail (a file, a database cursor) implements
//! `ThrowingIterator<T, E>` instead, so a `for` over it, or a call through it, must catch or declare
//! `E` (DEC-774 (a)): an implementation may not throw more than the interface it implements declares.
pub(in crate::cli) const ITERATOR_PRELUDE: &str = r#"
interface Iterator<T> {
    function hasNext(): bool;
    function next(): T;
}
interface ThrowingIterator<T, E> {
    function hasNext(): bool throws E;
    function next(): T throws E;
}
"#;
