//! `ParamBag` and `HeaderBag` asked for one name. A handler asks for a few of the names a request came with, so
//! the text it came in is searched: a map of all of them costs more than every search a handler does.

use super::head::{Head, COOKIES, HEADERS, QUERY};
use super::no_items;
use super::query::{self, text};
use crate::native::{parg, NativeEval, NativeFn};
use crate::types::Ty;
use crate::value::faults::FAULT_INDEX_OOB;
use crate::value::{alloc, Instance, Part, Value};
use std::any::Any;
use std::ops::ControlFlow;
use std::rc::Rc;

/// The longest text that is searched. With a longer one the map is made, once, and asked: whoever sends the
/// request picks its length, and each question would cost that much again.
const SEARCHED: usize = 1024;

const NO_BAG: &str = "a bag holds a (Map<string, List<string>>)";

/// What to do with a value found; `Break`: it was the last one wanted.
type Take<'a> = &'a mut dyn FnMut(Value) -> Result<ControlFlow<()>, String>;

/// Give `take` the values that the bag `bag` of `source` has for `key`, in their order. `false`: its text is too long to be
/// searched.
fn search(source: &dyn Any, bag: Part, key: &str, take: Take) -> Result<bool, String> {
    let Some(head) = source.downcast_ref::<Head>() else {
        return Ok(false);
    };
    let len = match bag {
        QUERY => head.query().len(),
        HEADERS | COOKIES => head.lines.as_ref().map_or(0, |lines| lines.len()),
    };
    if len > SEARCHED {
        return Ok(false);
    }
    match bag {
        QUERY => query::values_of(head.query(), key, |v| take(Value::Str(v)))?,
        // `key` is in lower case: the bag's methods see to that.
        HEADERS => {
            for (name, value) in head.headers() {
                let same = name.len() == key.len()
                    && (name.bytes().zip(key.bytes())).all(|(n, k)| n.to_ascii_lowercase() == k);
                if same && take(Value::Str(text(value)?))?.is_break() {
                    break;
                }
            }
        }
        COOKIES => {
            for (name, value) in head.cookies() {
                if name == key && take(Value::Str(text(value)?))?.is_break() {
                    break;
                }
            }
        }
    }
    Ok(true)
}

/// Give `take` the values of `key` in the text that `bag` still is, in their order; whether there is one. `None`: the bag
/// is a map, or its text is too long to be searched.
fn values_of(bag: &Instance, key: &Value, take: Take) -> Result<Option<bool>, String> {
    let Value::Str(name) = key else {
        return Err("a bag is asked for a (string)".into());
    };
    let source = match &*bag.fields.borrow() {
        fields if fields[..].iter().any(Option::is_some) => None,
        fields => fields
            .part()
            .map(|(source, part)| (Rc::clone(source), part)),
    };
    if let Some((source, part)) = source {
        let mut there = false;
        let mut seen = |v| {
            there = true;
            take(v)
        };
        if search(&*source, part, name, &mut seen)? {
            return Ok(Some(there));
        }
    }
    Ok(None)
}

/// The values of `key` in the map of `bag`. A bag that a program made can have a name without a value.
///
/// Program code can call these natives with an object of a class of its own that has the name of a bag: nothing is
/// taken for granted of its fields.
fn held(bag: &Instance, key: &Value) -> Result<Option<Rc<Vec<Value>>>, String> {
    let Some(Value::Map(map)) = bag.read_named("data")? else {
        return Err(NO_BAG.into());
    };
    let Some(held) = map.find(key).transpose()?.flatten() else {
        return Ok(None);
    };
    match held {
        Value::List(held) if matches!(held.first(), None | Some(Value::Str(_))) => {
            Ok(Some(Rc::clone(held)))
        }
        _ => Err(NO_BAG.into()),
    }
}

/// `paramFirst(bag, name) -> string?`: the first value, `null` for a name that is not there.
fn first(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Instance(bag), key] = args else {
        return Err("Http.paramFirst expects (bag, string)".into());
    };
    let mut found = None;
    let searched = values_of(bag, key, &mut |v| {
        found = Some(v);
        Ok(ControlFlow::Break(()))
    })?;
    if searched.is_none() {
        if let Some(held) = held(bag, key)? {
            found = Some(held.first().ok_or(FAULT_INDEX_OOB)?.clone());
        }
    }
    Ok(found.unwrap_or(Value::Null))
}

/// `paramHas(bag, name) -> bool`.
fn has(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Instance(bag), key] = args else {
        return Err("Http.paramHas expects (bag, string)".into());
    };
    Ok(Value::Bool(
        match values_of(bag, key, &mut |_| Ok(ControlFlow::Break(())))? {
            Some(there) => there,
            None => held(bag, key)?.is_some(),
        },
    ))
}

/// `paramAll(bag, name) -> List<string>`: every value, none for a name that is not there.
fn all(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Instance(bag), key] = args else {
        return Err("Http.paramAll expects (bag, string)".into());
    };
    let mut found = Vec::new();
    let searched = values_of(bag, key, &mut |v| {
        alloc::push(&mut found, v)?;
        Ok(ControlFlow::Continue(()))
    })?;
    if searched.is_none() {
        // The list itself and no copy: the sender of a request picks its length.
        if let Some(held) = held(bag, key)? {
            return Ok(Value::List(held));
        }
    }
    Ok(if found.is_empty() {
        no_items()
    } else {
        Value::List(Rc::new(found))
    })
}

type Eval = fn(&[Value], &mut String) -> Result<Value, String>;

/// The natives of this module: each bag class has its own three, as a parameter has one type.
pub(super) fn rows() -> [NativeFn; 6] {
    let row = |name, bag: &str, ret, eval: Eval, php: fn(&[String]) -> String| NativeFn {
        module: "Core.Native.Http",
        name,
        params: vec![Ty::Named(bag.into(), vec![]), Ty::String],
        ret,
        pure: true,
        eval: NativeEval::Pure(eval),
        lift_from: &[],
        php,
    };
    // The calls are in the bag's own methods, so the private map is in reach.
    let first_php = |a: &[String]| {
        let held = format!("{}->data[{}]", parg(a, 0), parg(a, 1));
        let none = "throw new \\Error('index or key not found: 0')";
        format!("(isset({held}) ? ({held}[0] ?? {none}) : null)")
    };
    let has_php = |a: &[String]| format!("isset({}->data[{}])", parg(a, 0), parg(a, 1));
    let all_php = |a: &[String]| format!("({}->data[{}] ?? [])", parg(a, 0), parg(a, 1));
    let text = || Ty::Optional(Box::new(Ty::String));
    let texts = || Ty::List(Box::new(Ty::String));
    [
        row("paramFirst", "ParamBag", text(), first, first_php),
        row("paramAll", "ParamBag", texts(), all, all_php),
        row("paramHas", "ParamBag", Ty::Bool, has, has_php),
        row("headerFirst", "HeaderBag", text(), first, first_php),
        row("headerAll", "HeaderBag", texts(), all, all_php),
        row("headerHas", "HeaderBag", Ty::Bool, has, has_php),
    ]
}
