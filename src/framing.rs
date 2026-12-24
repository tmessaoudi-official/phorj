//! The `Content-Length` framing of the language server and the debug adapter (`phg lsp`,
//! `phg debug --dap`): one reader for both.
//!
//! The length is a number another program wrote. It is never trusted as an allocation size: a message
//! may be at most [`MAX_MESSAGE`] long, and the buffer grows with the bytes that really arrive.

use std::io::{self, BufRead, Read};

/// The longest message body read. An editor sends whole files; 64 MiB is far beyond any source file.
const MAX_MESSAGE: u64 = 64 * 1024 * 1024;

/// The longest header block read (the two headers the protocols define take under 100 bytes).
const MAX_HEADERS: u64 = 16 * 1024;

/// Read one message body. `Ok(None)` at the end of the input; an empty body for a header block with no
/// `Content-Length`. A length that is not a number, or is too long, is an error that ends the session:
/// where the next message starts is not known any more.
pub(crate) fn read_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut length: Option<u64> = None;
    let mut headers = reader.by_ref().take(MAX_HEADERS);
    loop {
        let mut line = String::new();
        if headers.read_line(&mut line)? == 0 {
            if headers.limit() == 0 {
                return Err(bad(format!(
                    "message headers longer than {MAX_HEADERS} bytes"
                )));
            }
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("Content-Length") {
                length = Some(parse_length(value.trim())?);
            }
        }
    }
    let Some(length) = length else {
        return Ok(Some(String::new()));
    };
    let mut body = Vec::new();
    reader.by_ref().take(length).read_to_end(&mut body)?;
    if (body.len() as u64) < length {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            format!("the input ended inside a message of {length} bytes"),
        ));
    }
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

fn parse_length(value: &str) -> io::Result<u64> {
    match value.parse::<u64>() {
        Ok(n) if n <= MAX_MESSAGE => Ok(n),
        Ok(n) => Err(bad(format!(
            "a message of {n} bytes is longer than the limit ({MAX_MESSAGE})"
        ))),
        Err(e) => Err(bad(format!("invalid Content-Length `{value}`: {e}"))),
    }
}

fn bad(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(input: &str) -> io::Result<Option<String>> {
        read_message(&mut io::Cursor::new(input.as_bytes()))
    }

    #[test]
    fn messages_follow_each_other_until_the_input_ends() {
        let input = "Content-Length: 2\r\n\r\n{}content-length:3\r\nX: y\r\n\r\n[1]\r\n";
        let mut cur = io::Cursor::new(input.as_bytes());
        assert_eq!(read_message(&mut cur).unwrap().as_deref(), Some("{}"));
        assert_eq!(read_message(&mut cur).unwrap().as_deref(), Some("[1]"));
        assert_eq!(read_message(&mut cur).unwrap().as_deref(), Some(""));
        assert_eq!(read_message(&mut cur).unwrap(), None);
    }

    #[test]
    fn a_length_is_never_an_allocation_size() {
        for n in [
            "18446744073709551615",
            "18446744073709551616",
            "9223372036854775807",
            "-1",
            "many",
            "",
        ] {
            let e = read(&format!("Content-Length: {n}\r\n\r\n{{}}")).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{n}: {e}");
        }
        // Within the limit, but the bytes never come.
        let e = read("Content-Length: 60000000\r\n\r\n{}").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof, "{e}");
    }

    #[test]
    fn headers_that_never_end_are_an_error() {
        let e = read(&"x".repeat(MAX_HEADERS as usize + 1)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
    }
}
