//! `Regex.first` / `Regex.all` (DEC-554) and the `RegexMatch` value every match-returning native builds
//! (split out of `natives.rs`, Invariant 13).
//!
//! A match answers by POSITION and by NAME. `texts` and `starts` hold every group by index — group 0 is
//! the whole match — with `null` where a group did not take part; `groups` holds the participating NAMED
//! captures, as DEC-295 defined it. Offsets are BYTE offsets, the unit `String.substring` and
//! `String.length` use, and exactly what the PHP twin reads from `PREG_OFFSET_CAPTURE`.

use super::engine::Caps;
use super::natives::{engine_of, named_pairs};
use crate::value::{alloc, build_map, library, Value};
use std::rc::Rc;

/// What a `RegexMatch` without groups takes: the object, its four fields, a map and two lists of one.
const MATCH_SIZE: usize = 448;

/// The hand-built `RegexMatch`.
pub(super) fn match_value(s: &str, names: &[String], caps: &Caps) -> Result<Value, String> {
    let (ws, we) = caps.whole;
    alloc::admit::<u8>(MATCH_SIZE)?;
    let matched = alloc::text(&s[ws..we])?;
    let groups = build_map(named_pairs(s, names, caps)?)?;
    let mut texts = alloc::vec(caps.groups.len() + 1)?;
    let mut starts = alloc::vec(caps.groups.len() + 1)?;
    let start = |at: usize| {
        let at = i64::try_from(at).map_err(|_| "Regex: a match offset overflows int")?;
        Ok::<Value, String>(Value::Int(at))
    };
    texts.push(matched.clone());
    starts.push(start(ws)?);
    for g in &caps.groups {
        texts.push(g.map_or(Ok(Value::Null), |(a, b)| alloc::text(&s[a..b]))?);
        starts.push(g.map_or(Ok(Value::Null), |(a, _)| start(a))?);
    }
    Ok(library!(RegexMatch {
        groups: Value::Map(Rc::new(groups)),
        matched: matched,
        starts: Value::List(Rc::new(starts)),
        texts: Value::List(Rc::new(texts))
    }))
}

/// `Regex.first(Regex, string) -> RegexMatch?` — the first match, else `null`.
pub(super) fn regex_first(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [re, Value::Str(s)] => {
            let engine = engine_of(re)?;
            match engine.captures_first(s)? {
                None => Ok(Value::Null),
                Some(caps) => match_value(s, &engine.group_names(), &caps),
            }
        }
        _ => Err("Regex.first expects (Regex, string)".into()),
    }
}

/// `Regex.all(Regex, string) -> List<RegexMatch>` — every match, left to right (empty if none).
pub(super) fn regex_all(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [re, Value::Str(s)] => {
            let engine = engine_of(re)?;
            let names = engine.group_names();
            let all = engine.captures_all(s)?;
            let mut out = alloc::vec(all.len())?;
            for caps in &all {
                out.push(match_value(s, &names, caps)?);
            }
            Ok(Value::List(Rc::new(out)))
        }
        _ => Err("Regex.all expects (Regex, string)".into()),
    }
}
