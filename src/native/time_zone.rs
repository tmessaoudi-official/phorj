//! `Core.Native.Time` — the system-zone seam of R2a (DEC-721): which zone file or rule `TZ` names, and
//! a zone file's bytes. Everything else (reading the file, the rule, the offsets) is the pure-Phorj
//! `Core.Time` prelude (`time_zone_prelude.rs`), so the legs agree by construction. The PHP twin
//! (`transpile::time_zone_php`) resolves the same way; PHP's own zone is never asked (under `php -n`
//! it is always UTC, the evidence in DEC-721).
//!
//! They are `pure: false`: they read the environment and the filesystem.
//!
//! `frozenZone`/`freezeZone` keep the zone a test pinned beside the pinned clock (`super::freeze`), not
//! in a static of the prelude: under `phg serve` a pin made in the web entry outlives the request.

use super::*;
use crate::types::Ty;
use crate::value::Value;
use std::io::Read;
use std::path::Path;

/// The largest zone file read. Real ones are under 4 KiB; a bigger regular file is not a zone file.
pub(crate) const ZONE_FILE_CAP: u64 = 1 << 20;

/// What names the system zone, as glibc resolves it (`tzset`): `TZ` unset, or `:` alone, is
/// `/etc/localtime` (absent: UTC by configuration); `TZ` empty is UTC; otherwise, a leading `:`
/// dropped, a name starting with `/` is a path and any other is under `TZDIR` (default
/// `/usr/share/zoneinfo`). A name that is no regular file is a POSIX rule — whether it parses is the
/// prelude's call. Answers `utc`, `file:<path>`, `rule:<text>` or `error:<why>` (DEC-723).
pub(crate) fn zone_source() -> String {
    if cfg!(windows) {
        return "error:the system zone cannot be read on Windows yet".into();
    }
    let name = match std::env::var_os("TZ") {
        None => return local_default(),
        Some(v) => match v.into_string() {
            Ok(s) => s,
            Err(_) => return "error:TZ is not valid UTF-8".into(),
        },
    };
    if name.is_empty() {
        return "utc".into();
    }
    let name = name.strip_prefix(':').unwrap_or(&name);
    if name.is_empty() {
        return local_default();
    }
    let path = if name.starts_with('/') {
        name.to_string()
    } else {
        let dir = match std::env::var("TZDIR") {
            Ok(d) if !d.is_empty() => d,
            _ => "/usr/share/zoneinfo".to_string(),
        };
        format!("{dir}/{name}")
    };
    if Path::new(&path).is_file() {
        format!("file:{path}")
    } else {
        format!("rule:{name}")
    }
}

fn local_default() -> String {
    if Path::new("/etc/localtime").is_file() {
        "file:/etc/localtime".into()
    } else {
        "utc".into()
    }
}

/// A regular file's bytes, at most [`ZONE_FILE_CAP`]; `None` for anything else. The kind is checked
/// before the open, so a FIFO or a device is never opened (opening a FIFO waits for a writer).
pub(crate) fn zone_file(path: &str) -> Option<Vec<u8>> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(ZONE_FILE_CAP + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= ZONE_FILE_CAP).then_some(bytes)
}

fn native_zone_source(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(Value::Str(zone_source().into())),
        _ => Err("Time.zoneSource expects ()".into()),
    }
}

fn native_zone_file(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(p)] => {
            let bytes = zone_file(p).unwrap_or_default();
            Ok(Value::List(std::rc::Rc::new(
                bytes
                    .into_iter()
                    .map(|b| Value::Int(i64::from(b)))
                    .collect(),
            )))
        }
        _ => Err("Time.zoneFile expects (string)".into()),
    }
}

fn native_frozen_zone(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(super::freeze::zone().unwrap_or(Value::Null)),
        _ => Err("Time.frozenZone expects ()".into()),
    }
}

fn native_freeze_zone(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Null] => super::freeze::set_zone(None),
        [z @ Value::Instance(_)] => super::freeze::set_zone(Some(z.clone())),
        _ => return Err("Time.freezeZone expects (Zone?)".into()),
    }
    Ok(Value::Unit)
}

pub(crate) fn time_zone_natives() -> Vec<NativeFn> {
    let zone = || Ty::Optional(Box::new(Ty::Named("Zone".to_string(), vec![])));
    vec![
        NativeFn {
            module: "Core.Native.Time",
            name: "frozenZone",
            params: vec![],
            ret: zone(),
            pure: false,
            eval: NativeEval::Pure(native_frozen_zone),
            lift_from: &[],
            php: |_| "__phorj_tz_frozen()".to_string(),
        },
        NativeFn {
            module: "Core.Native.Time",
            name: "freezeZone",
            params: vec![zone()],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(native_freeze_zone),
            lift_from: &[],
            php: |a| format!("__phorj_tz_frozen({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Native.Time",
            name: "zoneSource",
            params: vec![],
            ret: Ty::String,
            pure: false,
            eval: NativeEval::Pure(native_zone_source),
            lift_from: &[],
            php: |_| "__phorj_tz_source()".to_string(),
        },
        NativeFn {
            module: "Core.Native.Time",
            name: "zoneFile",
            params: vec![Ty::String],
            ret: Ty::List(Box::new(Ty::Int)),
            pure: false,
            eval: NativeEval::Pure(native_zone_file),
            lift_from: &[],
            php: |a| format!("__phorj_tz_file({})", parg(a, 0)),
        },
    ]
}

#[cfg(test)]
#[path = "time_zone_tests.rs"]
mod tests;
