//! The checks against the plain ones they replaced, which split a text into its parts.

use super::{is_email, is_url};

fn email_by_parts(s: &str) -> bool {
    if s.contains("..") {
        return false;
    }
    let mut it = s.splitn(2, '@');
    let local = it.next().unwrap_or("");
    let Some(domain) = it.next() else {
        return false; // no '@'
    };
    if domain.contains('@') {
        return false; // more than one '@'
    }
    if local.is_empty()
        || !local
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'%' | b'+' | b'-'))
    {
        return false;
    }
    let Some((head, tld)) = domain.rsplit_once('.') else {
        return false; // undotted domain (e.g. `localhost`)
    };
    if tld.len() < 2 || !tld.bytes().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    !head.is_empty()
        && head.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn url_by_parts(s: &str) -> bool {
    let rest = if let Some(r) = s.strip_prefix("https://") {
        r
    } else if let Some(r) = s.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host_end = rest
        .bytes()
        .position(|c| c == b':' || c == b'/')
        .unwrap_or(rest.len());
    let host = &rest[..host_end];
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return false;
    }
    let mut tail = &rest[host_end..];
    if let Some(after) = tail.strip_prefix(':') {
        let port_end = after.bytes().position(|c| c == b'/').unwrap_or(after.len());
        let port = &after[..port_end];
        if port.is_empty() || !port.bytes().all(|c| c.is_ascii_digit()) {
            return false;
        }
        tail = &after[port_end..];
    }
    if tail.is_empty() {
        return true;
    }
    let Some(path) = tail.strip_prefix('/') else {
        return false; // trailing bytes that are neither a port nor a `/`-path
    };
    path.bytes().all(|c| c > 0x20)
}

/// Every text of up to `most` of the `pieces`, one after the other.
fn every_text(pieces: &[&str], most: usize, check: &mut dyn FnMut(&str)) {
    fn longer(text: &mut String, pieces: &[&str], left: usize, check: &mut dyn FnMut(&str)) {
        check(text);
        if left == 0 {
            return;
        }
        for piece in pieces {
            let len = text.len();
            text.push_str(piece);
            longer(text, pieces, left - 1, check);
            text.truncate(len);
        }
    }
    longer(&mut String::new(), pieces, most, check);
}

#[test]
fn an_email_is_what_its_parts_make_it() {
    let (mut yes, mut all) = (0, 0);
    let pieces = ["a", "com", "7", ".", "@", "-", "_", "\n", "é"];
    every_text(&pieces, 6, &mut |text| {
        assert_eq!(is_email(text.as_bytes()), email_by_parts(text), "{text:?}");
        yes += i32::from(is_email(text.as_bytes()));
        all += 1;
    });
    assert!(all > 500_000 && yes > 300, "{yes} of {all}");
}

#[test]
fn a_url_is_what_its_parts_make_it() {
    let (mut yes, mut all) = (0, 0);
    let pieces = ["a", "9", ".", ":", "/", "-", "#", " ", "\n", "é"];
    for scheme in ["http://", "https://", "http:/", "httpss://", "HTTP://", ""] {
        every_text(&pieces, 5, &mut |rest| {
            let text = format!("{scheme}{rest}");
            assert_eq!(is_url(text.as_bytes()), url_by_parts(&text), "{text:?}");
            yes += i32::from(is_url(text.as_bytes()));
            all += 1;
        });
    }
    assert!(all > 500_000 && yes > 1_000, "{yes} of {all}");
}

/// Every byte in every place where a class decides.
#[test]
fn every_character_in_every_place() {
    for c in (0..=0x17F).filter_map(char::from_u32) {
        for form in [
            "#@b.co", "a#b@b.co", "a@#.co", "a@b#c.co", "a@b.c#", "a@b.co#",
        ] {
            let text = form.replace('#', &c.to_string());
            assert_eq!(is_email(text.as_bytes()), email_by_parts(&text), "{text:?}");
        }
        for form in [
            "http://#",
            "http://a#",
            "http://a:#",
            "http://a:1#",
            "http://a/#",
            "#ttp://a",
        ] {
            let text = form.replace('#', &c.to_string());
            assert_eq!(is_url(text.as_bytes()), url_by_parts(&text), "{text:?}");
        }
    }
}
