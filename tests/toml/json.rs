//! A small JSON reader and toml-test's value comparison, for `tests/toml/main.rs`. The crate has no
//! dev-dependencies, so the expected `.json` files are read here.

#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

pub fn parse(text: &str) -> Result<J, String> {
    let cs: Vec<char> = text.chars().collect();
    let mut at = 0;
    let v = value(&cs, &mut at)?;
    skip_ws(&cs, &mut at);
    if at != cs.len() {
        return Err(format!("trailing text at {at}"));
    }
    Ok(v)
}

fn skip_ws(cs: &[char], at: &mut usize) {
    while *at < cs.len() && matches!(cs[*at], ' ' | '\t' | '\n' | '\r') {
        *at += 1;
    }
}

fn value(cs: &[char], at: &mut usize) -> Result<J, String> {
    skip_ws(cs, at);
    let c = *cs.get(*at).ok_or("unexpected end")?;
    match c {
        '{' => {
            *at += 1;
            let mut out = Vec::new();
            skip_ws(cs, at);
            if cs.get(*at) == Some(&'}') {
                *at += 1;
                return Ok(J::Obj(out));
            }
            loop {
                skip_ws(cs, at);
                let J::Str(k) = string(cs, at)? else {
                    unreachable!()
                };
                skip_ws(cs, at);
                if cs.get(*at) != Some(&':') {
                    return Err(format!("expected ':' at {at}"));
                }
                *at += 1;
                out.push((k, value(cs, at)?));
                skip_ws(cs, at);
                match cs.get(*at) {
                    Some(',') => *at += 1,
                    Some('}') => {
                        *at += 1;
                        return Ok(J::Obj(out));
                    }
                    _ => return Err(format!("expected ',' or '}}' at {at}")),
                }
            }
        }
        '[' => {
            *at += 1;
            let mut out = Vec::new();
            skip_ws(cs, at);
            if cs.get(*at) == Some(&']') {
                *at += 1;
                return Ok(J::Arr(out));
            }
            loop {
                out.push(value(cs, at)?);
                skip_ws(cs, at);
                match cs.get(*at) {
                    Some(',') => *at += 1,
                    Some(']') => {
                        *at += 1;
                        return Ok(J::Arr(out));
                    }
                    _ => return Err(format!("expected ',' or ']' at {at}")),
                }
            }
        }
        '"' => string(cs, at),
        't' | 'f' | 'n' => {
            for (word, v) in [
                ("true", J::Bool(true)),
                ("false", J::Bool(false)),
                ("null", J::Null),
            ] {
                let w: Vec<char> = word.chars().collect();
                if cs[*at..].starts_with(&w) {
                    *at += w.len();
                    return Ok(v);
                }
            }
            Err(format!("bad literal at {at}"))
        }
        _ => {
            let start = *at;
            while *at < cs.len() && matches!(cs[*at], '-' | '+' | '.' | 'e' | 'E' | '0'..='9') {
                *at += 1;
            }
            if start == *at {
                return Err(format!("unexpected {c:?} at {at}"));
            }
            Ok(J::Num(cs[start..*at].iter().collect()))
        }
    }
}

fn hex4(cs: &[char], at: &mut usize) -> Result<u32, String> {
    let h: String = cs.get(*at..*at + 4).ok_or("short \\u")?.iter().collect();
    *at += 4;
    u32::from_str_radix(&h, 16).map_err(|e| e.to_string())
}

fn string(cs: &[char], at: &mut usize) -> Result<J, String> {
    if cs.get(*at) != Some(&'"') {
        return Err(format!("expected a string at {at}"));
    }
    *at += 1;
    let mut s = String::new();
    loop {
        let c = *cs.get(*at).ok_or("unterminated string")?;
        *at += 1;
        match c {
            '"' => return Ok(J::Str(s)),
            '\\' => {
                let e = *cs.get(*at).ok_or("bad escape")?;
                *at += 1;
                match e {
                    '"' => s.push('"'),
                    '\\' => s.push('\\'),
                    '/' => s.push('/'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'u' => {
                        let hi = hex4(cs, at)?;
                        let cp = if (0xD800..0xDC00).contains(&hi) {
                            if cs.get(*at) != Some(&'\\') || cs.get(*at + 1) != Some(&'u') {
                                return Err("lone surrogate".into());
                            }
                            *at += 2;
                            let lo = hex4(cs, at)?;
                            0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                        } else {
                            hi
                        };
                        s.push(char::from_u32(cp).ok_or("bad code point")?);
                    }
                    _ => return Err(format!("bad escape {e:?}")),
                }
            }
            _ => s.push(c),
        }
    }
}

/// A float as toml-test writes it (`inf`, `+inf`, `-nan`, `3.14`) or as Phorj prints it (`NaN`).
fn float(s: &str) -> Option<f64> {
    match s.trim_start_matches('+') {
        "inf" => Some(f64::INFINITY),
        "-inf" => Some(f64::NEG_INFINITY),
        "nan" | "-nan" | "NaN" | "-NaN" => Some(f64::NAN),
        t => t.parse().ok(),
    }
}

/// A date-time as toml-test's checker compares it: upper case, `T` for a space, and the fraction
/// without trailing zeros (`.6` equals `.600`).
fn datetime(s: &str) -> String {
    let up = s.to_uppercase().replacen(' ', "T", 1);
    let Some(dot) = up.find('.') else { return up };
    let end = up[dot + 1..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(up.len(), |i| dot + 1 + i);
    let frac = up[dot + 1..end].trim_end_matches('0');
    let head = &up[..dot];
    let tail = &up[end..];
    if frac.is_empty() {
        format!("{head}{tail}")
    } else {
        format!("{head}.{frac}{tail}")
    }
}

fn field<'a>(o: &'a [(String, J)], k: &str) -> Option<&'a J> {
    o.iter().find(|(n, _)| n == k).map(|(_, v)| v)
}

/// Compares an actual tagged value with toml-test's expected one; `Err` names the first difference.
pub fn same(actual: &J, expected: &J, path: &str) -> Result<(), String> {
    match (actual, expected) {
        (J::Obj(a), J::Obj(e)) => {
            let tagged = e.len() == 2 && field(e, "type").is_some() && field(e, "value").is_some();
            if tagged {
                return leaf(a, e, path);
            }
            if a.len() != e.len() {
                return Err(format!("{path}: {} keys, expected {}", a.len(), e.len()));
            }
            for (k, ev) in e {
                let av = field(a, k).ok_or(format!("{path}: missing key {k:?}"))?;
                same(av, ev, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        (J::Arr(a), J::Arr(e)) => {
            if a.len() != e.len() {
                return Err(format!("{path}: {} items, expected {}", a.len(), e.len()));
            }
            for (i, (av, ev)) in a.iter().zip(e).enumerate() {
                same(av, ev, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        _ => Err(format!("{path}: {actual:?}, expected {expected:?}")),
    }
}

fn leaf(a: &[(String, J)], e: &[(String, J)], path: &str) -> Result<(), String> {
    let (Some(J::Str(at)), Some(J::Str(av))) = (field(a, "type"), field(a, "value")) else {
        return Err(format!("{path}: not a tagged value: {a:?}"));
    };
    let (Some(J::Str(et)), Some(J::Str(ev))) = (field(e, "type"), field(e, "value")) else {
        return Err(format!("{path}: bad expected value"));
    };
    if at != et {
        return Err(format!("{path}: type {at}, expected {et}"));
    }
    let ok = match et.as_str() {
        "float" => match (float(av), float(ev)) {
            (Some(x), Some(y)) => (x.is_nan() && y.is_nan()) || x == y,
            _ => false,
        },
        "integer" => av.parse::<i64>().ok() == ev.parse::<i64>().ok() && av.parse::<i64>().is_ok(),
        "datetime" | "datetime-local" | "date-local" | "time-local" => datetime(av) == datetime(ev),
        _ => av == ev,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{path}: {et} {av:?}, expected {ev:?}"))
    }
}
