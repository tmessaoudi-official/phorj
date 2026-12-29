//! `Validation.isEmail` and `Validation.isUrl`: passes over the bytes, looked up in a table of classes.
//! A character past ASCII is made of bytes >= 0x80, which are in no class but a URL's path.

const LETTER: u8 = 1;
/// `[A-Za-z0-9-]`: a label of a domain.
const LABEL: u8 = 2;
/// `[A-Za-z0-9.-]`: the host of a URL.
const HOST: u8 = 4;
/// `[A-Za-z0-9._%+-]`: what stands before the `@`.
const LOCAL: u8 = 8;
/// `[^\x00-\x20]`: the path of a URL.
const PATH: u8 = 16;

const CLASSES: [u8; 256] = {
    let mut of = [0; 256];
    let mut i = 0;
    while i < 256 {
        let c = i as u8;
        let letter = c.is_ascii_alphabetic();
        let label = letter || c.is_ascii_digit() || c == b'-';
        let host = label || c == b'.';
        let local = host || matches!(c, b'_' | b'%' | b'+');
        of[i] = (letter as u8 * LETTER)
            | (label as u8 * LABEL)
            | (host as u8 * HOST)
            | (local as u8 * LOCAL)
            | ((c > 0x20) as u8 * PATH);
        i += 1;
    }
    of
};

fn is(c: u8, class: u8) -> bool {
    CLASSES[c as usize] & class != 0
}

/// How many of the first bytes are in `class`.
fn run(s: &[u8], class: u8) -> usize {
    s.iter().position(|&c| !is(c, class)).unwrap_or(s.len())
}

/// `^(?!.*\.\.)[A-Za-z0-9._%+-]+@[A-Za-z0-9-][A-Za-z0-9.-]*\.[A-Za-z]{2,}$` (D flag).
/// A syntactic e-mail check (not a semantic/deliverability one): a local part, `@`, then a DOTTED
/// domain whose final label (TLD) is >= 2 ASCII letters, so `user@localhost` is false. Two dots in a
/// row are rejected anywhere: before the `@` by looking at the byte before each dot, after it because
/// a label is never empty. Same strings as the PCRE: what it accepts holds no `\n` (every class
/// excludes it, and the `D` flag pins `$` to the absolute end), so `(?!.*\.\.)` sees all of it.
pub(crate) fn is_email(s: &[u8]) -> bool {
    let mut before = 0;
    let mut at = 0;
    loop {
        match s.get(at) {
            Some(b'@') => break,
            Some(&c) if is(c, LOCAL) && !(c == b'.' && before == b'.') => before = c,
            _ => return false,
        }
        at += 1;
    }
    if at == 0 {
        return false;
    }
    // Labels of the domain, one after the other; the last one is the TLD.
    let mut rest = &s[at + 1..];
    let mut dotted = false;
    loop {
        let label = run(rest, LABEL);
        match rest.get(label) {
            Some(b'.') if label > 0 => rest = &rest[label + 1..],
            Some(_) => return false,
            None => return dotted && label >= 2 && run(rest, LETTER) == label,
        }
        dotted = true;
    }
}

/// `^https?://[A-Za-z0-9.-]+(:[0-9]+)?(/[^\x00-\x20]*)?$` (D flag).
/// A syntactic URL check: an `http`/`https` scheme, a host of `[A-Za-z0-9.-]`, an optional `:port`
/// (digits), and an optional `/path` of any bytes > 0x20. The path class is `[^\x00-\x20]` rather than
/// `[^\s]`: the same as the scan here, and it sidesteps PCRE's `\s`-set (a divergence hazard). The `D`
/// flag pins `$` to the absolute end (no trailing-`\n` acceptance).
pub(crate) fn is_url(s: &[u8]) -> bool {
    let Some(rest) = s.strip_prefix(b"http") else {
        return false;
    };
    let rest = rest.strip_prefix(b"s").unwrap_or(rest);
    let Some(rest) = rest.strip_prefix(b"://") else {
        return false;
    };
    let host = run(rest, HOST);
    if host == 0 {
        return false;
    }
    let mut rest = &rest[host..];
    if let Some(port) = rest.strip_prefix(b":") {
        let digits = port.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return false;
        }
        rest = &port[digits..];
    }
    match rest.split_first() {
        None => true,
        Some((b'/', path)) => run(path, PATH) == path.len(),
        Some(_) => false,
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
