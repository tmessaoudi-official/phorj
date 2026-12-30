//! `String.levenshtein`, `similarText` and `similarTextPercent`: PHP's distances, counted in CODE
//! POINTS (DEC-847, over DEC-243's bytes), so `"café"` and `"cafe"` are one edit apart on every leg.
//! ASCII text is compared as bytes, where the two units are the same. The PHP twins are in
//! `transpile/text_edge_php.rs`.

use super::{parg, NativeEval, NativeFn};
use crate::types::Ty;
use crate::value::{alloc, Value};

/// Run `f` on the two texts as units that are whole characters.
macro_rules! by_code_point {
    ($a:expr, $b:expr, $f:ident) => {
        if $a.is_ascii() && $b.is_ascii() {
            $f($a.as_bytes(), $b.as_bytes())
        } else {
            let chars = |s: &str| alloc::collect(s.chars().count(), 0, s.chars());
            $f(&chars($a)?, &chars($b)?)
        }
    };
}

/// Wagner-Fischer with unit costs over two rows of the table.
fn edit_distance<T: PartialEq>(a: &[T], b: &[T]) -> Result<i64, String> {
    let mut prev = alloc::collect(b.len() + 1, 0, 0..=b.len() as i64)?;
    let mut cur = alloc::filled(&0i64, b.len() + 1)?;
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i as i64 + 1;
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + i64::from(ca != cb);
            cur[j + 1] = sub.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    Ok(prev[b.len()])
}

/// PHP's `php_similar_str`: the longest common run, then the same on both sides of it.
fn common_units<T: PartialEq>(a: &[T], b: &[T]) -> i64 {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    // The first run found wins a tie, as in PHP's scan.
    let (mut pos1, mut pos2, mut max) = (0usize, 0usize, 0usize);
    for i in 0..a.len() {
        for j in 0..b.len() {
            let mut k = 0;
            while i + k < a.len() && j + k < b.len() && a[i + k] == b[j + k] {
                k += 1;
            }
            if k > max {
                (pos1, pos2, max) = (i, j, k);
            }
        }
    }
    if max == 0 {
        return 0;
    }
    max as i64
        + common_units(&a[..pos1], &b[..pos2])
        + common_units(&a[pos1 + max..], &b[pos2 + max..])
}

fn text_levenshtein(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(a), Value::Str(b)] => Ok(Value::Int(by_code_point!(a, b, edit_distance)?)),
        _ => Err("String.levenshtein expects (string, string)".into()),
    }
}

fn text_similar(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(a), Value::Str(b)] => Ok(Value::Int(by_code_point!(a, b, common_units))),
        _ => Err("String.similarText expects (string, string)".into()),
    }
}

/// PHP's by-reference `$percent` as a value: twice the common characters over both lengths, `0.0` when
/// both texts are empty.
fn text_similar_percent(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(a), Value::Str(b)] => {
            let total = (a.chars().count() + b.chars().count()) as f64;
            if total == 0.0 {
                return Ok(Value::Float(0.0));
            }
            let sim = by_code_point!(a, b, common_units) as f64;
            Ok(Value::Float(sim * 200.0 / total))
        }
        _ => Err("String.similarTextPercent expects (string, string)".into()),
    }
}

/// The registrations. PHP's `levenshtein` and `similar_text` do not lift here: they count bytes, as
/// `strlen` does.
pub(crate) fn distance_natives() -> Vec<NativeFn> {
    let two = || vec![Ty::String, Ty::String];
    vec![
        NativeFn {
            module: "Core.String",
            name: "levenshtein",
            params: two(),
            ret: Ty::Int,
            pure: true,
            eval: NativeEval::Pure(text_levenshtein),
            lift_from: &[],
            php: |a| format!("__phorj_levenshtein({}, {})", parg(a, 0), parg(a, 1)),
        },
        NativeFn {
            module: "Core.String",
            name: "similarText",
            params: two(),
            ret: Ty::Int,
            pure: true,
            eval: NativeEval::Pure(text_similar),
            lift_from: &[],
            php: |a| {
                format!(
                    "__phorj_similar_text({}, {}, false)",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.String",
            name: "similarTextPercent",
            params: two(),
            ret: Ty::Float,
            pure: true,
            eval: NativeEval::Pure(text_similar_percent),
            lift_from: &[],
            php: |a| format!("__phorj_similar_text({}, {}, true)", parg(a, 0), parg(a, 1)),
        },
    ]
}
