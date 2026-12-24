//! Editing `phorj.json` (`phg add` / `phg remove`): one entry of `require` changes and nothing else.
//!
//! The edit works on the parsed JSON itself, never on the [`Manifest`](crate::pm::Manifest) model. The
//! model holds only the keys this toolchain knows, so writing a file back from it deleted every other
//! key (DEC-845: a key `phg add` does not know is kept). Key order, unknown keys, and the text of every
//! other dependency survive; only the white space becomes the standard two-space form.

use crate::pm::json::Json;
use crate::pm::manifest::{SourceSpec, KNOWN_EDITIONS};
use crate::pm::semver::VersionReq;

/// The document a first `phg add` starts from when there is no `phorj.json`: stamped with the current
/// edition (DEC-321). An existing file without one is never rewritten to add it.
pub fn fresh() -> Json {
    Json::Obj(vec![(
        "edition".into(),
        Json::Str(KNOWN_EDITIONS[0].to_string()),
    )])
}

/// Add `name` to `require`, or replace its source where it stands. A new entry goes before the first
/// name that sorts after it, so a sorted list stays sorted and an unsorted one keeps its order.
pub fn set_dependency(doc: &mut Json, name: &str, source: &SourceSpec) -> Result<(), String> {
    let spec = source_to_json(source);
    let deps = require_mut(doc)?;
    // A reader takes the last of two equal keys, so that one is replaced and the earlier ones go.
    if let Some(last) = deps.iter().rposition(|(n, _)| n == name) {
        deps[last].1 = spec;
        let mut at = 0;
        deps.retain(|(n, _)| {
            at += 1;
            n != name || at == last + 1
        });
        return Ok(());
    }
    let at = deps
        .iter()
        .position(|(n, _)| n.as_str() > name)
        .unwrap_or(deps.len());
    deps.insert(at, (name.to_string(), spec));
    Ok(())
}

/// Drop `name` from `require`. `Ok(false)` when it is not there.
pub fn remove_dependency(doc: &mut Json, name: &str) -> Result<bool, String> {
    let deps = require_mut(doc)?;
    let before = deps.len();
    deps.retain(|(n, _)| n != name);
    Ok(deps.len() != before)
}

/// The `require` object, created at the end of the document when it is absent.
fn require_mut(doc: &mut Json) -> Result<&mut Vec<(String, Json)>, String> {
    let Json::Obj(top) = doc else {
        return Err("phorj.json: top level must be a JSON object".to_string());
    };
    let at = match top.iter().rposition(|(k, _)| k == "require") {
        Some(at) => at,
        None => {
            top.push(("require".into(), Json::Obj(Vec::new())));
            top.len() - 1
        }
    };
    match &mut top[at].1 {
        Json::Obj(deps) => Ok(deps),
        _ => Err("phorj.json: `require` must be an object".to_string()),
    }
}

fn source_to_json(s: &SourceSpec) -> Json {
    match s {
        SourceSpec::Registry(req) => Json::Str(req_to_string(req)),
        SourceSpec::Git { url, git_ref } => Json::Obj(vec![
            ("git".into(), Json::Str(url.clone())),
            ("ref".into(), Json::Str(git_ref.clone())),
        ]),
        SourceSpec::Path(p) => Json::Obj(vec![("path".into(), Json::Str(p.clone()))]),
    }
}

fn req_to_string(req: &VersionReq) -> String {
    match req {
        VersionReq::Any => "*".to_string(),
        VersionReq::Exact(v) => v.to_string(),
        VersionReq::Caret(v) => format!("^{v}"),
        VersionReq::Tilde(v, _) => format!("~{v}"),
    }
}

#[cfg(test)]
#[path = "manifest_edit_tests.rs"]
mod tests;
