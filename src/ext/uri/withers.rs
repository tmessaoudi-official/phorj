//! The component withers of `Core.UriModule` over parsed [`Parts`]: each returns the changed
//! components, or the message PHP's `Uri\Rfc3986\Uri` gives for the same call. Pure.

use super::kernel::{self, Parts, UriErr};

pub(super) const MSG_PORT_RANGE: &str = "The port is out of range";

pub(super) fn malformed(component: &str) -> String {
    format!("The specified {component} is malformed")
}

fn check(ok: bool, component: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(malformed(component))
    }
}

/// Userinfo and port belong to a host; a URI without one refuses to take them.
fn needs_host(p: &Parts, set: bool, component: &str) -> Result<(), String> {
    if set && p.host.is_none() {
        return Err(format!("Cannot set a {component} without having a host"));
    }
    Ok(())
}

pub(super) fn with_scheme(mut p: Parts, v: Option<&str>) -> Result<Parts, String> {
    check(v.is_none_or(kernel::valid_scheme), "scheme")?;
    p.scheme = v.map(str::to_string);
    Ok(p)
}

pub(super) fn with_user_info(mut p: Parts, v: Option<&str>) -> Result<Parts, String> {
    needs_host(&p, v.is_some(), "userinfo")?;
    check(v.is_none_or(kernel::valid_userinfo), "userinfo")?;
    p.userinfo = v.map(str::to_string);
    Ok(p)
}

/// A first host in front of a relative path makes that path absolute: `a` becomes `//h/a`, not `//ha`.
/// The bare root goes, as in the twin: `s:/` becomes `s://h`.
pub(super) fn with_host(mut p: Parts, v: Option<&str>) -> Result<Parts, String> {
    match v {
        None if p.userinfo.is_some() => {
            return Err("Cannot remove the host from a URI that has a userinfo".to_string());
        }
        None if p.port.is_some() => {
            return Err("Cannot remove the host from a URI that has a port".to_string());
        }
        None => p.host = None,
        Some(h) => {
            check(kernel::valid_host(h), "host")?;
            if p.host.is_none() && p.path == "/" {
                p.path.clear();
            } else if !p.path.is_empty() && !p.path.starts_with('/') {
                p.path.insert(0, '/');
            }
            p.host = Some(h.to_string());
        }
    }
    Ok(p)
}

pub(super) fn with_port(mut p: Parts, v: Option<i64>) -> Result<Parts, String> {
    needs_host(&p, v.is_some(), "port")?;
    let digits = v.map(|n| n.to_string());
    match digits.as_deref().map_or(Ok(()), kernel::valid_port) {
        Ok(()) => p.port = digits,
        Err(UriErr::Malformed) => return Err(malformed("port")),
        Err(UriErr::PortRange) => return Err(MSG_PORT_RANGE.to_string()),
    }
    Ok(p)
}

pub(super) fn with_path(mut p: Parts, v: &str) -> Result<Parts, String> {
    // Without a host any path is accepted: recomposition keeps it from reading as an authority or a
    // scheme (`kernel_norm::path_text`).
    check(kernel::valid_path(v, p.host.is_some(), true), "path")?;
    p.path = v.to_string();
    Ok(p)
}

pub(super) fn with_query(mut p: Parts, v: Option<&str>) -> Result<Parts, String> {
    check(v.is_none_or(kernel::valid_query_or_fragment), "query")?;
    p.query = v.map(str::to_string);
    Ok(p)
}

pub(super) fn with_fragment(mut p: Parts, v: Option<&str>) -> Result<Parts, String> {
    check(v.is_none_or(kernel::valid_query_or_fragment), "fragment")?;
    p.fragment = v.map(str::to_string);
    Ok(p)
}
