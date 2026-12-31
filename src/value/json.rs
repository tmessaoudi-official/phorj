//! A value of the library's `Json`, held in place: a number, a truth value or a text needs no object of its own.
//!
//! Every value of the `Json` that `import Core.Json` brings has this form, on both engines and from every
//! library function. An enum `Json` that a program declares is a [`Value::Enum`] like any other
//! ([`EnumDecl::is_json`](crate::ast::EnumDecl::is_json) tells them apart).

use super::{Value, ValueMap};
use crate::phstr::PhStr;
use std::ops::Deref;
use std::rc::Rc;

/// One node of a JSON document.
#[derive(Debug, Clone)]
pub enum JsonNode {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(PhStr),
    Array(Links<Vec<Value>>),
    Object(Links<ValueMap<Value>>),
    /// An array or an object of a parsed text that was checked and not read yet (DEC-294).
    #[cfg(feature = "json")]
    Later(Rc<LazyJson>),
}

/// An array or object inside a parsed text: the text, shared by every node of one parse, and where in it
/// this one begins.
#[cfg(feature = "json")]
#[derive(Debug)]
pub struct LazyJson {
    pub src: PhStr,
    pub start: usize,
    /// How many elements or members it has, a repeated key counted each time.
    pub held: usize,
    /// This node once it was read: every copy of the value shares it, so it is read once. Never kept in the
    /// document around it, which would make a cycle.
    pub cached: std::cell::OnceCell<JsonNode>,
}

/// The variants of `Json`, in the order of their declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonCase {
    Null,
    Bool,
    Int,
    Float,
    String,
    Array,
    Object,
}

impl JsonCase {
    pub const ALL: [JsonCase; 7] = [
        JsonCase::Null,
        JsonCase::Bool,
        JsonCase::Int,
        JsonCase::Float,
        JsonCase::String,
        JsonCase::Array,
        JsonCase::Object,
    ];

    pub fn name(self) -> &'static str {
        match self {
            JsonCase::Null => "Null",
            JsonCase::Bool => "Bool",
            JsonCase::Int => "Int",
            JsonCase::Float => "Float",
            JsonCase::String => "String",
            JsonCase::Array => "Array",
            JsonCase::Object => "Object",
        }
    }

    /// The case of that name.
    pub fn named(name: &str) -> Option<JsonCase> {
        JsonCase::ALL.into_iter().find(|case| case.name() == name)
    }

    /// How many values the constructor takes.
    pub fn arity(self) -> usize {
        usize::from(self != JsonCase::Null)
    }
}

impl JsonNode {
    /// What the constructor of `case` makes of its argument. The checker rules out every `Err`.
    pub fn made(case: JsonCase, payload: Option<Value>) -> Result<JsonNode, String> {
        Ok(match (case, payload) {
            (JsonCase::Null, None) => JsonNode::Null,
            (JsonCase::Bool, Some(Value::Bool(b))) => JsonNode::Bool(b),
            (JsonCase::Int, Some(Value::Int(n))) => JsonNode::Int(n),
            (JsonCase::Float, Some(Value::Float(f))) => JsonNode::Float(f),
            (JsonCase::String, Some(Value::Str(s))) => JsonNode::Str(s),
            (JsonCase::Array, Some(Value::List(xs))) => JsonNode::Array(Links(xs)),
            (JsonCase::Object, Some(Value::Map(m))) => JsonNode::Object(Links(m)),
            (case, _) => return Err(format!("malformed Json node `{}`", case.name())),
        })
    }

    /// Which variant it is: known without reading an unread node.
    #[inline]
    pub fn case(&self) -> JsonCase {
        match self {
            JsonNode::Null => JsonCase::Null,
            JsonNode::Bool(_) => JsonCase::Bool,
            JsonNode::Int(_) => JsonCase::Int,
            JsonNode::Float(_) => JsonCase::Float,
            JsonNode::Str(_) => JsonCase::String,
            JsonNode::Array(_) => JsonCase::Array,
            JsonNode::Object(_) => JsonCase::Object,
            #[cfg(feature = "json")]
            JsonNode::Later(l) if l.src.as_bytes().get(l.start) == Some(&b'[') => JsonCase::Array,
            #[cfg(feature = "json")]
            JsonNode::Later(_) => JsonCase::Object,
        }
    }

    /// The node itself, read one level when it was not yet. The fault is that of a memory with no room for
    /// the level.
    #[inline]
    pub fn opened(&self) -> Result<&JsonNode, String> {
        match self {
            #[cfg(feature = "json")]
            JsonNode::Later(l) => crate::ext::json::read_level(l),
            read => Ok(read),
        }
    }

    /// A copy of what it holds, as the value a `match` binds; `None` for `Null`.
    pub fn payload(&self) -> Result<Option<Value>, String> {
        Ok(Some(match self.opened()? {
            JsonNode::Bool(b) => Value::Bool(*b),
            JsonNode::Int(n) => Value::Int(*n),
            JsonNode::Float(f) => Value::Float(*f),
            JsonNode::Str(s) => Value::Str(s.clone()),
            JsonNode::Array(xs) => Value::List(xs.shared()),
            JsonNode::Object(m) => Value::Map(m.shared()),
            JsonNode::Null => return Ok(None),
            #[cfg(feature = "json")]
            JsonNode::Later(_) => return Err("a Json node was read twice (internal error)".into()),
        }))
    }

    /// Whether it holds other nodes.
    #[inline]
    pub fn holds_values(&self) -> bool {
        matches!(self.case(), JsonCase::Array | JsonCase::Object)
    }
}

/// The nodes that a container holds, shared like a list. The last holder frees them one by one with a count
/// of the depth (`free.rs`), so that a chain of any length needs no more stack.
#[derive(Debug)]
pub struct Links<T: Linked>(pub(super) Rc<T>);

/// What [`Links`] can hold.
pub trait Linked {
    fn each_value(&mut self, f: impl FnMut(&mut Value));
}

impl Linked for Vec<Value> {
    fn each_value(&mut self, f: impl FnMut(&mut Value)) {
        self.iter_mut().for_each(f);
    }
}

impl Linked for ValueMap<Value> {
    fn each_value(&mut self, f: impl FnMut(&mut Value)) {
        self.values_mut().for_each(f);
    }
}

impl<T: Linked> Links<T> {
    /// The container itself, held once more.
    #[inline]
    pub fn shared(&self) -> Rc<T> {
        Rc::clone(&self.0)
    }

    pub fn new(held: T) -> Links<T> {
        Links(Rc::new(held))
    }
}

impl<T: Linked> Clone for Links<T> {
    #[inline]
    fn clone(&self) -> Self {
        Links(Rc::clone(&self.0))
    }
}

impl<T: Linked> Deref for Links<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_fits_where_a_value_fits() {
        assert_eq!(std::mem::size_of::<JsonNode>(), 24);
        assert_eq!(std::mem::size_of::<Value>(), 32);
    }

    #[test]
    fn every_case_gives_back_what_it_was_made_of() {
        let made = |case, payload: Option<Value>| {
            let node = JsonNode::made(case, payload.clone()).unwrap();
            assert_eq!(node.case(), case);
            assert_eq!(JsonCase::named(case.name()), Some(case));
            assert_eq!(usize::from(payload.is_some()), case.arity());
            let back = node.payload().unwrap();
            assert_eq!(format!("{back:?}"), format!("{payload:?}"));
        };
        made(JsonCase::Null, None);
        made(JsonCase::Bool, Some(Value::Bool(true)));
        made(JsonCase::Int, Some(Value::Int(-7)));
        made(JsonCase::Float, Some(Value::Float(0.5)));
        made(JsonCase::String, Some(Value::Str("é".into())));
        made(
            JsonCase::Array,
            Some(Value::List(Rc::new(vec![Value::Json(JsonNode::Null)]))),
        );
        made(
            JsonCase::Object,
            Some(Value::Map(Rc::new(ValueMap::default()))),
        );
        let wrong = JsonNode::made(JsonCase::Int, Some(Value::Bool(true)));
        assert_eq!(wrong.unwrap_err(), "malformed Json node `Int`");
    }
}
