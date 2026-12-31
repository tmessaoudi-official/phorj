//! The memory a mail takes until it is sent (DEC-778): the library copies what it is given and never asks,
//! so it is asked for here before the message is built.

use super::handles::{Att, Draft};
use crate::phstr::PhStr;
use crate::value::alloc;
use lettre::message::Mailbox;

/// The most `body`, a `text` or a file, takes once it is encoded. The library takes base64 when more than a
/// third of it is `foreign` (`=` is not, though it is escaped) and for a file that is not ASCII; anything
/// else is sent as it is or as quoted-printable. With it, how often that is held at once until it is sent: made,
/// joined into one text, and copied to be signed or sent. What is not base64 doubles as it is made, and once more
/// where lines start with a dot.
fn encoded(body: &[u8], text: bool) -> (usize, usize) {
    let (mut escaped, mut foreign, mut alone, mut last) = (0usize, 0usize, 0usize, 0u8);
    for &b in body {
        if b == b'=' {
            escaped += 1;
        } else if !matches!(b, b'\t' | b' '..=b'~') {
            foreign += 1;
        }
        if matches!(b, b'\r' | b'\n') && matches!(last, b' ' | b'\t') {
            escaped += 1; // a blank at the end of a line
        }
        if b == b'\n' && last != b'\r' {
            alone += 1; // becomes two bytes in a text
        }
        last = b;
    }
    let carried = body.len() + alone;
    if foreign > body.len() / 3 || !text && !body.is_ascii() {
        return (carried + carried / 8 * 3 + 8, 4);
    }
    // Three bytes for one, and three more at the end of each line of 76.
    let quoted = body.len() + 2 * (escaped + foreign + 1);
    (quoted + quoted / 20 + 8, 7)
}

/// How much an address or its name takes for each of its bytes: the library reads the header back, and a
/// name one letter at a time.
const NAMES: usize = 96;

/// The same for a subject, the name of a file and the head of its part: a word with one letter that is not
/// ASCII is written on its own, six times as long, and the head is copied three times to be signed.
const HEADS: usize = 32;

/// Refuse to derive the text of a page when it does not fit: the text, a tag, the text without its empty
/// lines, and what is left of it without blanks around.
pub(super) fn of_derived(html: &str) -> Result<(), String> {
    alloc::admit::<u8>(alloc::product(html.len(), 4)?)
}

/// Refuse `draft`, sent with `plain` as its text, when the forms it takes until it is sent do not fit.
pub(super) fn of_draft(draft: &Draft, plain: Option<&str>) -> Result<(), String> {
    let len = |text: &Option<PhStr>| text.as_ref().map_or(0, |t| t.len());
    let html = draft.html.as_ref().map_or("", |h| h.as_str());
    let held = |body: &[u8], text| {
        let (size, times) = encoded(body, text);
        size.saturating_mul(times)
    };
    let texts = [plain.unwrap_or(""), html].map(|t| held(t.as_bytes(), true));
    let files = draft.attachments.iter().map(|a| held(&a.bytes, false));
    let bodies = texts
        .into_iter()
        .chain(files)
        .fold(0, usize::saturating_add);
    let given = |b: &Mailbox| {
        let email: &str = b.email.as_ref();
        email.len() + b.name.as_ref().map_or(0, String::len) + alloc::HEADERS
    };
    let boxes = draft.from.iter().chain(&draft.reply_to);
    let boxes = boxes.chain(&draft.to).chain(&draft.cc).chain(&draft.bcc);
    let named = |a: &Att| a.filename.len() + a.mime.len() + len(&a.cid) + 4 * alloc::HEADERS;
    let heads = draft.attachments.iter().map(named).sum::<usize>() + len(&draft.subject);
    let boxes = alloc::product(boxes.map(given).sum::<usize>(), NAMES)?;
    let heads = alloc::product(heads, HEADS)?;
    alloc::admit::<u8>(bodies.saturating_add(boxes).saturating_add(heads))
}

#[cfg(test)]
mod tests {
    use super::encoded;
    use lettre::message::{Attachment, SinglePart};

    /// What the library makes of `body`, without the head of the part.
    fn made(part: SinglePart) -> usize {
        let part = part.formatted();
        let head = part
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("a head");
        part.len() - head - 4
    }

    #[test]
    fn a_body_is_never_longer_than_counted() {
        let octets = || "application/octet-stream".parse().expect("a type");
        let units: [&[u8]; 16] = [
            b"a",
            b"=",
            b".\n",
            b" \n",
            b"\r",
            b"\n",
            b"\r\n",
            b"\t\r\n",
            b"=\n",
            b"a\r",
            b"= ",
            "\u{e9}".as_bytes(),
            "a\u{e9}b".as_bytes(),
            "\u{4e2d}".as_bytes(),
            "aa\u{e9}aaa=".as_bytes(),
            b"short line of text\n",
        ];
        for unit in units {
            for times in [0, 1, 2, 25, 76, 77, 1000, 5001] {
                let body = unit.repeat(times);
                let (of_file, of_text) = (encoded(&body, false).0, encoded(&body, true).0);
                let file = Attachment::new("f".into()).body(body.clone(), octets());
                assert!(made(file) <= of_file, "a file of {times} times {unit:?}");
                let text = String::from_utf8(body).expect("a text");
                assert!(
                    made(SinglePart::plain(text)) <= of_text,
                    "a text of {times} times {unit:?}"
                );
            }
        }
        let bytes: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
        let file = Attachment::new("f".into()).body(bytes.clone(), octets());
        assert!(made(file) <= encoded(&bytes, false).0);
    }

    #[test]
    fn an_ordinary_text_is_not_counted_much_too_high() {
        let text = b"A line of an ordinary letter, with a few words.\n".repeat(1000);
        assert!(encoded(&text, true).0 < text.len() * 6 / 5);
        let chinese = "\u{4e2d}\u{6587}".repeat(1000);
        assert!(encoded(chinese.as_bytes(), true).0 < chinese.len() * 3 / 2);
    }
}
