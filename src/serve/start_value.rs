//! The value of a served program's start function (`#[Entry(kind: EntryKind.WebStart)]`, DEC-761): run
//! once, before the first web entry, its value copied to every worker. A [`Value`] is shared by `Rc` and
//! cannot leave its thread, so it travels as [`Plain`].

use crate::ast::FunctionDecl;
use crate::diagnostic::Diagnostic;
use crate::value::{HKey, Value};
use std::io::Write;
use std::rc::Rc;

enum Plain {
    Int(i64),
    Bool(bool),
    Str(String),
    Bytes(Vec<u8>),
    List(Vec<Plain>),
    Map(Vec<(Plain, Plain)>),
}

/// The web entry's arguments: none, or the start function's value.
pub(super) struct StartValue(Option<Plain>);

impl StartValue {
    /// Run the start function through `call` when the program has one. What it printed goes to the
    /// server's stdout: a banner belongs there, once.
    pub(super) fn run(
        start: Option<&FunctionDecl>,
        call: impl FnOnce(&FunctionDecl) -> Result<(Value, String), Diagnostic>,
    ) -> Result<StartValue, Diagnostic> {
        let Some(start) = start else {
            return Ok(StartValue(None));
        };
        let (value, out) = call(start)?;
        if !out.is_empty() {
            // A closed stdout loses the text and stops nothing, as for a request's output.
            let mut so = std::io::stdout().lock();
            let _ = so.write_all(out.as_bytes()).and_then(|()| so.flush());
        }
        match plain(&value) {
            Some(p) => Ok(StartValue(Some(p))),
            // The checker allows plain data only.
            None => Err(Diagnostic::runtime(format!(
                "serve: the start function `{}` returned {}, which cannot be copied to a worker",
                start.name,
                value.type_name()
            ))),
        }
    }

    /// The arguments, built on the calling thread.
    pub(super) fn args(&self) -> Vec<Value> {
        self.0.iter().map(value).collect()
    }
}

fn plain(v: &Value) -> Option<Plain> {
    Some(match v {
        Value::Int(n) => Plain::Int(*n),
        Value::Bool(b) => Plain::Bool(*b),
        Value::Str(s) => Plain::Str(s.as_str().to_string()),
        Value::Bytes(b) => Plain::Bytes(b.as_ref().clone()),
        Value::List(l) => Plain::List(l.iter().map(plain).collect::<Option<_>>()?),
        Value::Map(m) => Plain::Map(
            m.iter()
                .map(|(k, v)| Some((plain(&k.to_value())?, plain(v)?)))
                .collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}

fn value(p: &Plain) -> Value {
    match p {
        Plain::Int(n) => Value::Int(*n),
        Plain::Bool(b) => Value::Bool(*b),
        Plain::Str(s) => Value::Str(s.as_str().into()),
        Plain::Bytes(b) => Value::Bytes(Rc::new(b.clone())),
        Plain::List(l) => Value::List(Rc::new(l.iter().map(value).collect())),
        Plain::Map(m) => {
            let entry = |(k, v): &(Plain, Plain)| Some((HKey::from_value(&value(k))?, value(v)));
            let entries: Vec<_> = m.iter().filter_map(entry).collect();
            Value::Map(Rc::new(entries.into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::Span;

    #[test]
    fn a_nested_value_survives_the_copy_and_anything_else_is_refused() {
        let entries = vec![
            (
                HKey::Str("a".into()),
                Value::List(Rc::new(vec![Value::Int(1), Value::Int(-2)])),
            ),
            (HKey::Int(7), Value::Bytes(Rc::new(vec![0, 255]))),
            (HKey::Bool(true), Value::Str("é".into())),
        ];
        let v = Value::Map(Rc::new(entries.into()));
        let start = FunctionDecl::synthetic(
            "start".into(),
            vec![],
            None,
            vec![],
            Span {
                start: 0,
                len: 0,
                line: 1,
                col: 1,
            },
        );
        let started = StartValue::run(Some(&start), |_| Ok((v.clone(), String::new())))
            .unwrap_or_else(|e| panic!("{e}"));
        let back = started.args();
        assert_eq!(back.len(), 1);
        assert_eq!(format!("{:?}", back[0]), format!("{v:?}"));
        assert!(StartValue::run(None, |_| panic!("no start function"))
            .is_ok_and(|s| s.args().is_empty()));
        assert!(StartValue::run(Some(&start), |_| Ok((Value::Float(1.0), String::new()))).is_err());
    }
}
