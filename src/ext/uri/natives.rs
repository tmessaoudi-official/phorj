//! `Core.Native.Uri` natives — the raw seam under the injected `Uri` class (DEC-240). All operate on
//! the Uri's stored RAW string (validated once at `parse`); fallible operations return either the
//! new raw string or a `<<E>>`-prefixed twin-exact error message (a raw URI can never start with
//! `<` — it is malformed everywhere — so the sentinel is collision-free). The prelude's
//! `UriError.fail` classifies the message into the typed taxonomy.
//!
//! PHP emissions wrap the twin directly (`Uri\Rfc3986\Uri` via the tiny `__phorj_uri*` helpers in
//! `runtime_php.rs`), so on the PHP leg the extension IS the implementation; the Rust kernel is
//! pinned to it by `kernel_tests.rs` + the probe record.

use super::kernel::{self, Parts, UriErr};
use super::withers::{self, MSG_PORT_RANGE};
use crate::value::{alloc, Value};

const EMARK: &str = "<<E>>";
const MSG_MALFORMED: &str = "The specified URI is malformed";
const MSG_BASE_NOT_ABS: &str = "The specified base URI must be absolute";

fn err_value(msg: &str) -> Value {
    Value::Str(format!("{EMARK}{msg}").into())
}

/// The single string argument of a getter/parse native.
fn arg_str<'a>(a: &'a [Value], what: &str) -> Result<&'a str, String> {
    match a.first() {
        Some(Value::Str(s)) => Ok(s),
        _ => Err(format!("{what}: expected a string argument")),
    }
}

/// Room for what a call makes of these texts: they are taken apart, changed and put together again, and
/// the segments of a path are listed.
fn room(texts: &[&str]) -> Result<(), String> {
    for s in texts {
        let segments = s.bytes().filter(|b| *b == b'/').count();
        alloc::admit::<[u8; 4]>(s.len())?;
        alloc::admit::<[&str; 2]>(segments)?;
    }
    Ok(())
}

/// Parse a STORED raw form — always valid by construction (only `parse`/withers mint them), so a
/// failure here is a phorj bug, surfaced loudly rather than masked.
fn stored(raw: &str) -> Result<Parts, String> {
    room(&[raw])?;
    kernel::parse(raw).map_err(|e| {
        format!("Core.UriModule internal: stored raw re-parse failed ({e:?}) for {raw:?}")
    })
}

pub(super) fn opt_str(v: Option<String>) -> Value {
    match v {
        Some(s) => Value::Str(s.into()),
        None => Value::Null,
    }
}

// ── parse / render ──────────────────────────────────────────────────────────────────────────────

pub(super) fn uri_parse(a: &[Value], _: &mut String) -> Result<Value, String> {
    let s = arg_str(a, "Uri.parse")?;
    room(&[s])?;
    Ok(match kernel::parse(s) {
        Ok(_) => Value::Str(s.into()),
        Err(UriErr::Malformed) => err_value(MSG_MALFORMED),
        Err(UriErr::PortRange) => err_value(MSG_PORT_RANGE),
    })
}

pub(super) fn uri_to_string(a: &[Value], _: &mut String) -> Result<Value, String> {
    let p = stored(arg_str(a, "Uri.toString")?)?;
    Ok(Value::Str(kernel::to_string_normalized(&p).into()))
}

// ── getters (normalized + raw) ──────────────────────────────────────────────────────────────────

pub(super) fn getter(
    a: &[Value],
    what: &str,
    f: impl Fn(&Parts) -> Value,
) -> Result<Value, String> {
    let p = stored(arg_str(a, what)?)?;
    Ok(f(&p))
}

/// Split a userinfo into `(username, password)` — password is `""` when no `:` (twin-probed),
/// and the getters return null only when the whole userinfo is absent.
pub(super) fn split_userinfo(u: &str) -> (&str, &str) {
    match u.split_once(':') {
        Some((n, p)) => (n, p),
        None => (u, ""),
    }
}

// ── withers ─────────────────────────────────────────────────────────────────────────────────────

/// Apply one component change to the stored URI and return the new raw form, or the twin's message.
fn changed(
    a: &[Value],
    what: &str,
    change: impl Fn(Parts) -> Result<Parts, String>,
) -> Result<Value, String> {
    let p = stored(arg_str(a, what)?)?;
    Ok(match change(p) {
        Ok(p) => Value::Str(kernel::recompose_raw(&p).into()),
        Err(msg) => err_value(&msg),
    })
}

/// A wither whose new value is a text, or `null` to clear the component.
pub(super) fn with_text(
    a: &[Value],
    what: &str,
    with: impl Fn(Parts, Option<&str>) -> Result<Parts, String>,
) -> Result<Value, String> {
    let v = match a.get(1) {
        Some(Value::Str(s)) => Some(s.as_str()),
        Some(Value::Null) => None,
        _ => return Err(format!("{what}: expected a string argument")),
    };
    room(&[v.unwrap_or_default()])?;
    changed(a, what, |p| with(p, v))
}

pub(super) fn uri_with_port(a: &[Value], _: &mut String) -> Result<Value, String> {
    let v = match a.get(1) {
        Some(Value::Int(n)) => Some(*n),
        Some(Value::Null) => None,
        _ => return Err("Uri.withPort: expected an int".into()),
    };
    changed(a, "Uri.withPort", |p| withers::with_port(p, v))
}

// ── resolve / equals ────────────────────────────────────────────────────────────────────────────

pub(super) fn uri_resolve(a: &[Value], _: &mut String) -> Result<Value, String> {
    let base = stored(arg_str(a, "Uri.resolve")?)?;
    let r = match a.get(1) {
        Some(Value::Str(s)) => s,
        _ => return Err("Uri.resolve: expected a string reference".into()),
    };
    room(&[r])?;
    // The twin reads the reference first, then looks at the base, then at the reference's port.
    Ok(match kernel::parse(r) {
        Err(UriErr::Malformed) => err_value(MSG_MALFORMED),
        _ if base.scheme.is_none() => err_value(MSG_BASE_NOT_ABS),
        Ok(rp) => Value::Str(kernel::recompose_raw(&kernel::resolve(&base, &rp)).into()),
        Err(UriErr::PortRange) => err_value(MSG_PORT_RANGE),
    })
}

pub(super) fn uri_equals(a: &[Value], _: &mut String) -> Result<Value, String> {
    let (x, y, include_fragment) = match a {
        [Value::Str(x), Value::Str(y), Value::Bool(f)] => (x, y, *f),
        _ => return Err("Uri.equals: expected (string, string, bool)".into()),
    };
    let mut px = stored(x)?;
    let mut py = stored(y)?;
    if !include_fragment {
        px.fragment = None;
        py.fragment = None;
    }
    Ok(Value::Bool(
        kernel::to_string_normalized(&px) == kernel::to_string_normalized(&py),
    ))
}
