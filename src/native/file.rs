use super::*;
use crate::types::Ty;
use crate::value::{alloc, Value};
use std::io::Write as _;

/// `path` for the system, which takes a copy of it.
fn sys(path: &str) -> Result<&str, String> {
    alloc::admit::<u8>(path.len())?;
    Ok(path)
}

fn file_read(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // Any read failure maps to `null` (the `string?` absent case), never a fault.
        [Value::Str(path)] => {
            let read = super::read::read_file(sys(path)?)?;
            let text = read.ok().and_then(|bytes| String::from_utf8(bytes).ok());
            Ok(text.map_or(Value::Null, |s| Value::Str(s.into())))
        }
        _ => Err("File.read expects (string)".into()),
    }
}
fn file_exists(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(path)] => Ok(Value::Bool(std::path::Path::new(sys(path)?).exists())),
        _ => Err("File.exists expects (string)".into()),
    }
}
fn file_write(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(path), Value::Str(contents)] => match std::fs::write(sys(path)?, contents) {
            Ok(()) => Ok(Value::Unit),
            Err(e) => Err(format!("File.write failed: {e}")),
        },
        _ => Err("File.write expects (string, string)".into()),
    }
}
fn file_append(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(path), Value::Str(contents)] => {
            let r = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(sys(path)?)
                .and_then(|mut f| f.write_all(contents.as_bytes()));
            match r {
                Ok(()) => Ok(Value::Unit),
                Err(e) => Err(format!("File.append failed: {e}")),
            }
        }
        _ => Err("File.append expects (string, string)".into()),
    }
}
fn file_delete(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(path)] => match std::fs::remove_file(sys(path)?) {
            Ok(()) => Ok(Value::Unit),
            Err(e) => Err(format!("File.delete failed: {e}")),
        },
        _ => Err("File.delete expects (string)".into()),
    }
}
fn file_rename(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(from), Value::Str(to)] => match std::fs::rename(sys(from)?, sys(to)?) {
            Ok(()) => Ok(Value::Unit),
            Err(e) => Err(format!("File.rename failed: {e}")),
        },
        _ => Err("File.rename expects (string, string)".into()),
    }
}
fn file_copy(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // Returns the number of bytes copied (PHP `copy` returns a bool; the byte count is the more
        // useful, still-deterministic-for-a-fixed-source value).
        [Value::Str(from), Value::Str(to)] => {
            match super::fs_bodies::copy_file(sys(from)?, sys(to)?) {
                Ok(n) => Ok(Value::Int(i64::try_from(n).unwrap_or(i64::MAX))),
                Err(e) => Err(format!("File.copy failed: {e}")),
            }
        }
        _ => Err("File.copy expects (string, string)".into()),
    }
}
fn file_size(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // `int?` — `null` when the path is missing/unreadable (composes with `??` / if-let), never a
        // fault. A file larger than i64::MAX bytes clamps (a 9-exabyte file is not a realistic input).
        [Value::Str(path)] => Ok(match std::fs::metadata(sys(path)?) {
            Ok(m) => Value::Int(i64::try_from(m.len()).unwrap_or(i64::MAX)),
            Err(_) => Value::Null,
        }),
        _ => Err("File.size expects (string)".into()),
    }
}

/// The `Core.File` registry entries (M3 Track B Wave 2; filesystem-mutation ops added 2026-07-01).
///
/// The mutation ops (`append`/`delete`/`rename`/`copy`) are `pure: false`: they mutate the filesystem
/// non-idempotently (append accumulates; delete/rename are stateful; copy creates), so a program
/// importing `Core.File` is now QUARANTINED from the byte-identity differential (the `Core.Process`
/// recipe — `uses_impure_native` derives the impure-module set from the `pure` flag). `read`/`exists`/
/// `write`/`size` stay `pure: true` (read-only or idempotent-overwrite), but they share the now-impure
/// module, so the whole surface is tested in `tests/filesystem.rs` under a controlled temp dir rather
/// than the auto-glob oracle.
pub(crate) fn file_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.File",
            name: "read",
            params: vec![Ty::String],
            ret: Ty::Optional(Box::new(Ty::String)),
            pure: true,
            eval: NativeEval::Pure(file_read),
            // `false` is a file that cannot be read, which an empty one (`""`) is not. PHP reads a folder as
            // `""`, faults on the name `''`, and folds `a/..` before the system sees that `a` is missing.
            lift_from: &[],
            php: |a| {
                format!(
                    "__phorj_fs_run(function($p){{if(str_contains($p,\"\\0\")||$p===''||!file_exists($p=__phorj_path($p))||is_dir($p)){{return null;}}$c=@file_get_contents($p);return $c===false||!preg_match('//u',$c)?null:$c;}}, {})",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "exists",
            params: vec![Ty::String],
            ret: Ty::Bool,
            pure: true,
            eval: NativeEval::Pure(file_exists),
            lift_from: &["file_exists"],
            php: |a| {
                format!(
                    "(fn($p) => !str_contains($p, \"\\0\") && !clearstatcache() && file_exists(__phorj_path($p)))({})",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "write",
            params: vec![Ty::String, Ty::String],
            ret: Ty::Void,
            pure: true,
            eval: NativeEval::Pure(file_write),
            lift_from: &["file_put_contents"],
            // Every mutator faults like the native legs: `\Error` is not an `\Exception`, so no
            // Phorj `catch` (which transpiles to `\Exception` or a user class) can catch it.
            php: |a| {
                format!(
                    "__phorj_fs_run(function($p,$c){{if(str_contains($p,\"\\0\")||!is_dir(dirname($p=__phorj_path($p)))||__phorj_fs_to_folder($p)||@file_put_contents($p,$c)===false){{throw new \\Error('File.write failed');}}}}, {}, {})",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "append",
            params: vec![Ty::String, Ty::String],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(file_append),
            lift_from: &[],
            php: |a| {
                format!(
                    "__phorj_fs_run(function($p,$c){{if(str_contains($p,\"\\0\")||!is_dir(dirname($p=__phorj_path($p)))||__phorj_fs_to_folder($p)||@file_put_contents($p,$c,FILE_APPEND)===false){{throw new \\Error('File.append failed');}}}}, {}, {})",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "delete",
            params: vec![Ty::String],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(file_delete),
            lift_from: &[],
            php: |a| {
                format!(
                    "__phorj_fs_run(function($p){{if(str_contains($p,\"\\0\")||__phorj_fs_refused($p=__phorj_path($p))||!@unlink($p)){{throw new \\Error('File.delete failed');}}}}, {})",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "rename",
            params: vec![Ty::String, Ty::String],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(file_rename),
            lift_from: &["rename"],
            php: |a| {
                format!(
                    "__phorj_fs_run(function($f,$t){{if(str_contains($f.$t,\"\\0\")||__phorj_fs_fixed($f=__phorj_path($f),$t=__phorj_path($t))||!@rename($f,$t)){{throw new \\Error('File.rename failed');}}}}, {}, {})",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "copy",
            params: vec![Ty::String, Ty::String],
            ret: Ty::Int,
            pure: false,
            eval: NativeEval::Pure(file_copy),
            // The byte count, as natively. In `std::fs::copy`'s order: open the target with no group or
            // other access, set the source's mode (a regular target only), THEN write, so a private file is
            // never readable through its copy (PHP's `copy` keeps no mode, and a `chmod` after it leaves a window). Only a regular
            // file copies, as natively. Arguments are evaluated once, through the closure's parameters.
            lift_from: &[],
            php: |a| {
                format!(
                    "__phorj_fs_run(function($f,$t){{if(str_contains($f.$t,\"\\0\")){{throw new \\Error('File.copy failed');}}$f=__phorj_path($f);$t=__phorj_path($t);$i=is_file($f)?@fopen($f,'rb'):false;$o=false;if($i!==false&&is_file($t)&&($s=fstat($i))['ino']===($d=stat($t))['ino']&&$s['dev']===$d['dev']){{fclose($i);return $s['size'];}}if($i!==false&&is_dir(dirname($t))&&!__phorj_fs_to_folder($t)){{$m=umask(0077);$o=@fopen($t,'wb');umask($m);}}clearstatcache(true,$t);$n=false;if($o!==false&&(DIRECTORY_SEPARATOR==='\\\\'||!is_file($t)||@chmod($t,fileperms($f)&07777))){{$n=@stream_copy_to_stream($i,$o);}}if($i!==false){{fclose($i);}}if($o!==false&&!fclose($o)){{$n=false;}}if($n===false){{throw new \\Error('File.copy failed');}}return $n;}}, {}, {})",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.File",
            name: "size",
            params: vec![Ty::String],
            ret: Ty::Optional(Box::new(Ty::Int)),
            // Read-only (like `read`/`exists`) → pure; the module is already impure via the mutation ops
            // below, so an example using `size` is quarantined regardless, but the flag stays honest.
            pure: true,
            eval: NativeEval::Pure(file_size),
            lift_from: &[],
            php: |a| {
                format!(
                    "__phorj_fs_run(function($p){{$n=str_contains($p,\"\\0\")?false:@filesize(__phorj_path($p));return $n===false?null:$n;}}, {})",
                    parg(a, 0)
                )
            },
        },
    ]
}

// ---- Core.Bytes ---------------------------------------------------------------------------------
// Octet-sequence natives bridging `bytes` ↔ `string` (M6 W0). `to_string` returns `string?` — `null`
// on invalid UTF-8 (composes with S2 `??` / if-let), never a fault. `len` is the BYTE count
// (`strlen`), unlike `Core.Text.length`, which counts codepoints (DEC-677) — the std stays extension-free (no mbstring). `slice` is a total,
// bounds-clamped half-open `[start, end)` (no fault, unlike list `xs[i]`). PHP strings are byte
// arrays, so the erasures are exact.

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
