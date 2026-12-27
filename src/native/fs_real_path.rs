//! `FileSystem.realPath(path)` (G11c, DEC-744): every link and every `.`/`..` resolved against the
//! disk, the file required to exist. The PHP twin is `__phorj_fs_real_path`
//! (`src/transpile/fs_real_path_php.rs`); the prelude wrapper is in `fs_prelude.rs`.
//!
//! The kinds the legs agree on: a missing file or dangling link is `NotFound`, a file used as a folder
//! `NotADirectory`, a link loop (ELOOP) the plain `FileSystemIoError`, a folder that cannot be searched
//! `PermissionDenied` (all through [`classify`]). `""` names nothing and is `NotFound` here, where
//! `canonicalize("")` would already say so; PHP's own `realpath('')` answers the working directory, so
//! the twin refuses it first.

use super::fs_bodies::wrap;
use super::fs_durable_table::php_wrapped;
use super::fs_error::{classify, marker};
use super::{NativeEval, NativeFn};
use crate::types::Ty;
use crate::value::Value;

fn real_path_inner(args: &[Value]) -> Result<Value, String> {
    let p = match args {
        [Value::Str(p)] => p.as_str(),
        _ => return Err("Core.FileSystemModule.__realPath expects (string path)".into()),
    };
    let resolved = std::fs::canonicalize(p).map_err(|e| classify("realPath", p, &e))?;
    match resolved.into_os_string().into_string() {
        Ok(s) => Ok(Value::Str(strip_verbatim(&s).into())),
        Err(_) => Err(marker(
            "FileSystemIoError",
            "realPath",
            p,
            "it resolves to a path that is not UTF-8",
        )),
    }
}

/// Windows' `canonicalize` answers the verbatim form (`\\?\C:\a`, `\\?\UNC\server\share\a`), which
/// no other Windows tool prints and PHP's `realpath` never returns: give the ordinary form back
/// (`C:\a`, `\\server\share\a`). Any other string is returned unchanged.
fn strip_verbatim(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return rest.to_string();
        }
    }
    s.to_string()
}

fn fs_real_path(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(real_path_inner(args)))
}

/// The registry row, appended to `Core.Native.FileSystem` by `registry_modules.rs`.
pub fn fs_real_path_natives() -> Vec<NativeFn> {
    vec![NativeFn {
        module: "Core.Native.FileSystem",
        name: "realPath",
        params: vec![Ty::String],
        ret: Ty::Named("FileSystemResult".into(), vec![Ty::String]),
        pure: false,
        eval: NativeEval::Pure(fs_real_path),
        lift_from: &[],
        php: |a| php_wrapped("__phorj_fs_real_path", a),
    }]
}

#[cfg(test)]
mod tests {
    use super::strip_verbatim;

    #[test]
    fn the_windows_verbatim_prefix_is_given_back_in_its_ordinary_form() {
        assert_eq!(strip_verbatim(r"\\?\C:\Users\a"), r"C:\Users\a");
        assert_eq!(
            strip_verbatim(r"\\?\UNC\server\share\a"),
            r"\\server\share\a"
        );
        // Not a drive: a verbatim path to a device or volume GUID is kept as it is.
        assert_eq!(strip_verbatim(r"\\?\Volume{1234}\a"), r"\\?\Volume{1234}\a");
        assert_eq!(strip_verbatim("/tmp/a"), "/tmp/a");
        assert_eq!(strip_verbatim(r"C:\a"), r"C:\a");
    }
}
