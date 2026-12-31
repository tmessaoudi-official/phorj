//! What the steps read from an enum value and make of one.

use super::put;
use crate::value::place::changed;
use crate::value::{JsonCase, JsonNode, Value};
use crate::vm::Vm;

impl Vm<'_> {
    /// The `i`th value inside the enum at `at` goes on the stack. `false`: that is for `exec_op`, and nothing changed.
    #[inline(always)]
    pub(super) fn payload(&mut self, at: usize, i: usize) -> bool {
        match &self.stack[at] {
            Value::Json(JsonNode::Int(n)) if i == 0 => {
                let n = *n;
                put::made(&mut self.stack, || Value::Int(n));
            }
            Value::Json(JsonNode::Object(m)) if i == 0 => {
                let m = m.shared();
                put::made(&mut self.stack, || Value::Map(m));
            }
            Value::Json(node) if i == 0 => {
                let Ok(Some(v)) = node.payload() else {
                    return false;
                };
                put::moved(&mut self.stack, v);
            }
            Value::Enum(ev) => {
                let Some(v) = ev.payload.as_slice().get(i).cloned() else {
                    return false;
                };
                put::moved(&mut self.stack, v);
            }
            _ => return false,
        }
        true
    }

    /// `Op::MakeEnum` of a case of `Json`.
    #[inline(always)]
    pub(super) fn make_json(&mut self, case: JsonCase) -> Result<(), String> {
        match (case, self.stack.last_mut()) {
            (JsonCase::Int, Some(top @ Value::Int(_))) => changed(top, |v| {
                let Value::Int(n) = v else {
                    return v;
                };
                Value::Json(JsonNode::Int(n))
            }),
            (JsonCase::Bool, Some(top @ Value::Bool(_))) => changed(top, |v| {
                let Value::Bool(b) = v else {
                    return v;
                };
                Value::Json(JsonNode::Bool(b))
            }),
            _ => {
                let payload = (case.arity() > 0).then(|| self.pop());
                let node = Value::Json(JsonNode::made(case, payload)?);
                put::moved(&mut self.stack, node);
            }
        }
        Ok(())
    }
}
