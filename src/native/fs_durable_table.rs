//! The registry rows of the durable file verbs (R3) and their PHP call sites; the bodies are in
//! `fs_durable.rs`, the PHP helpers in `src/transpile/fs_durable_php.rs`. Split from `fs_durable.rs`
//! to keep each file under the 300-line soft cap (Invariant 13).

use super::fs_bodies::wrap;
use super::fs_durable::{
    append_durable_with, create_new_with, link_info_inner, sync_folder, text_args,
    write_atomic_with,
};
use super::fs_durable_copy::copy_durable_with;
use super::fs_mode::{checked, fs_create_dir_mode, fs_set_mode};
use super::{NativeEval, NativeFn};
use crate::types::Ty;
use crate::value::Value;
use std::io::Write;

fn fs_write_atomic(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(
        text_args(args, "writeAtomic").and_then(|(p, d)| write_atomic_with(p, d, &sync_folder)),
    ))
}
fn fs_create_new(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(create_new("createNew", args)))
}
fn fs_create_new_bytes(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(create_new("createNewBytes", args)))
}
/// `(path, contents, int? mode)` (DEC-763).
fn create_new(op: &str, args: &[Value]) -> Result<Value, String> {
    let (rest, mode) = match args {
        [rest @ .., Value::Null] => (rest, None),
        [rest @ .., Value::Int(m)] => (rest, Some(*m)),
        _ => (args, None),
    };
    let (p, d) = text_args(rest, op)?;
    let mode = mode.map(|m| checked(op, p, m)).transpose()?;
    create_new_with(op, p, d, mode, &sync_folder)
}
fn fs_append_durable(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(text_args(args, "appendDurable").and_then(|(p, d)| {
        append_durable_with(p, d, &mut |f, b| f.write_all(b))
    })))
}
fn two_strings<'a>(args: &'a [Value], op: &str) -> Result<(&'a str, &'a str), String> {
    match args {
        [Value::Str(a), Value::Str(b)] => Ok((a.as_str(), b.as_str())),
        _ => Err(format!(
            "Core.FileSystemModule.__{op} expects (string from, string to)"
        )),
    }
}
fn fs_copy_atomic(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(two_strings(args, "copyAtomic").and_then(|(f, t)| {
        copy_durable_with("copyAtomic", f, t, true, &sync_folder)
    })))
}
fn fs_copy_new(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(two_strings(args, "copyNew").and_then(|(f, t)| {
        copy_durable_with("copyNew", f, t, false, &sync_folder)
    })))
}
fn fs_link_info(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(link_info_inner(args)))
}
fn fs_lock_for_process(args: &[Value], _out: &mut String) -> Result<Value, String> {
    Ok(wrap(super::fs_lock::lock_for_process_inner(args)))
}

/// The PHP call site: the helper returns `[ok, payload]`, wrapped into `FileSystemResult` HERE so the
/// classes bind in the caller's namespace (the DEC-313 R1 rule `fs.rs`'s `wrapped!` follows).
pub(super) fn php_wrapped(helper: &str, a: &[String]) -> String {
    format!(
        "(($__fsr = (error_clear_last() ?? {helper}({})))[0] ? new FileSystemResult_Ok($__fsr[1]) : new FileSystemResult_Err($__fsr[1]))",
        a.join(", ")
    )
}

/// `createNew` and `createNewBytes` share one PHP helper, told apart by the op name it reports.
fn op_first(op: &str, a: &[String]) -> Vec<String> {
    std::iter::once(format!("'{op}'"))
        .chain(a.iter().cloned())
        .collect()
}

/// The registry rows, appended to `Core.Native.FileSystem` by `registry_modules.rs`.
pub fn fs_durable_natives() -> Vec<NativeFn> {
    let res = |t: Ty| Ty::Named("FileSystemResult".into(), vec![t]);
    let unit = || res(Ty::Optional(Box::new(Ty::String)));
    let row = |name: &'static str,
               params: Vec<Ty>,
               ret: Ty,
               eval: fn(&[Value], &mut String) -> Result<Value, String>,
               php: fn(&[String]) -> String| NativeFn {
        module: "Core.Native.FileSystem",
        name,
        params,
        ret,
        pure: false,
        eval: NativeEval::Pure(eval),
        lift_from: &[],
        php,
    };
    vec![
        row(
            "writeAtomic",
            vec![Ty::String, Ty::String],
            unit(),
            fs_write_atomic,
            |a| php_wrapped("__phorj_fs_write_atomic", a),
        ),
        row(
            "createNew",
            vec![Ty::String, Ty::String, Ty::Optional(Box::new(Ty::Int))],
            unit(),
            fs_create_new,
            |a| php_wrapped("__phorj_fs_create_new_as", &op_first("createNew", a)),
        ),
        row(
            "createNewBytes",
            vec![Ty::String, Ty::Bytes, Ty::Optional(Box::new(Ty::Int))],
            unit(),
            fs_create_new_bytes,
            |a| php_wrapped("__phorj_fs_create_new_as", &op_first("createNewBytes", a)),
        ),
        row(
            "createDirMode",
            vec![Ty::String, Ty::Int],
            unit(),
            fs_create_dir_mode,
            |a| php_wrapped("__phorj_fs_create_dir_mode", a),
        ),
        row(
            "setMode",
            vec![Ty::String, Ty::Int],
            unit(),
            fs_set_mode,
            |a| php_wrapped("__phorj_fs_set_mode", a),
        ),
        row(
            "appendDurable",
            vec![Ty::String, Ty::String],
            unit(),
            fs_append_durable,
            |a| php_wrapped("__phorj_fs_append_durable", a),
        ),
        row(
            "copyAtomic",
            vec![Ty::String, Ty::String],
            unit(),
            fs_copy_atomic,
            |a| php_wrapped("__phorj_fs_copy_durable", &op_first("copyAtomic", a)),
        ),
        row(
            "copyNew",
            vec![Ty::String, Ty::String],
            unit(),
            fs_copy_new,
            |a| php_wrapped("__phorj_fs_copy_durable", &op_first("copyNew", a)),
        ),
        row(
            "linkInfo",
            vec![Ty::String],
            res(Ty::List(Box::new(Ty::Int))),
            fs_link_info,
            |a| php_wrapped("__phorj_fs_link_info", a),
        ),
        row(
            "lockForProcess",
            vec![Ty::String],
            res(Ty::Bool),
            fs_lock_for_process,
            |a| php_wrapped("__phorj_fs_lock_for_process", a),
        ),
    ]
}

#[cfg(test)]
mod tests {
    /// DEC-742: the call site clears PHP's last error before the helper runs, so a "No space left on
    /// device" warning left by an earlier call never relabels a later failure as FileSystemNoSpaceError.
    #[test]
    fn the_php_call_site_clears_the_last_error_first() {
        let got = super::php_wrapped("__h", &["$a".to_string(), "$b".to_string()]);
        assert!(
            got.starts_with("(($__fsr = (error_clear_last() ?? __h($a, $b)))[0] ?"),
            "{got}"
        );
    }
}
