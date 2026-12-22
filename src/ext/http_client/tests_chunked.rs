//! Chunked bodies: trailers, bodies cut anywhere, cost, limits.

use super::protocol::read_response;

fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, String> {
    super::chunked::read_chunked(&mut std::io::empty(), raw.to_vec())
}

#[test]
fn decode_chunked_reassembles_and_rejects_junk() {
    let body = b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n";
    assert_eq!(decode_chunked(body).unwrap(), b"Wikipedia");
    // A chunk-size extension is tolerated; garbage sizes are not.
    let ext = b"4;name=v\r\nWiki\r\n0\r\n\r\n";
    assert_eq!(decode_chunked(ext).unwrap(), b"Wiki");
    assert!(decode_chunked(b"zz\r\nx\r\n0\r\n\r\n").is_err());
    assert!(decode_chunked(b"5\r\nab\r\n").is_err());
}

#[test]
fn decode_chunked_refuses_a_size_larger_than_the_body() {
    // A size the body cannot hold is malformed, whatever its magnitude: an error, never a panic.
    for size in ["ffffffffffffffff", "fffffffffffffffe", "fffffffffffffffd"] {
        let raw = format!("{size}\r\nab\r\n0\r\n\r\n");
        assert!(decode_chunked(raw.as_bytes()).is_err(), "{size}");
    }
}

// ── Fixture-server round-trips ───────────────────────────────────────────────────────────────────────

/// A server that sends its answer `step` bytes at a time.
struct Dribble<'a> {
    left: &'a [u8],
    step: usize,
}

impl std::io::Read for Dribble<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.step.min(self.left.len()).min(buf.len());
        buf[..n].copy_from_slice(&self.left[..n]);
        self.left = &self.left[n..];
        Ok(n)
    }
}

const CHUNKED_HEAD: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";

#[test]
fn a_chunked_body_with_trailers_is_read_however_it_is_cut() {
    let raw = format!(
        "{CHUNKED_HEAD}4;name=v\r\nWiki\r\n7\r\n0\r\n\r\nab\r\n0\r\nX-Sum: 1\r\nX-Other: 2\r\n\r\n"
    );
    for step in 1..=raw.len() {
        let mut r = Dribble {
            left: raw.as_bytes(),
            step,
        };
        let got = read_response(&mut r).unwrap_or_else(|e| panic!("step {step}: {e}"));
        assert_eq!(got.body, b"Wiki0\r\n\r\nab", "step {step}");
    }
}

/// The cost of a body follows its size: two million small chunks, then a header and a body that
/// arrive a few bytes at a time, each took minutes when every read searched all bytes so far.
#[test]
fn a_response_cut_small_costs_no_more_than_its_size() {
    let t = std::time::Instant::now();
    let mut raw = CHUNKED_HEAD.to_string();
    for _ in 0..2_000_000 {
        raw += "1\r\na\r\n";
    }
    raw += "0\r\n\r\n";
    let mut r = Dribble {
        left: raw.as_bytes(),
        step: 4096,
    };
    assert_eq!(read_response(&mut r).expect("reads").body.len(), 2_000_000);
    let long = "y".repeat(900_000);
    let raw = format!(
        "HTTP/1.1 200 OK\r\nX: {long}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nT: 1\r\n\r\n"
    );
    let mut r = Dribble {
        left: raw.as_bytes(),
        step: 1,
    };
    assert!(read_response(&mut r).expect("reads").body.is_empty());
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}

#[test]
fn a_chunked_body_is_bounded_and_strict() {
    let fails = |raw: &str, kind: &str| {
        let e = decode_chunked(raw.as_bytes()).expect_err(raw);
        assert!(e.contains(kind), "{e}");
    };
    fails("4000001\r\n", "TooLargeError");
    fails("+4\r\nWiki\r\n0\r\n\r\n", "ProtocolError");
    fails("\r\n\r\n", "ProtocolError");
    fails("4\r\nWikixx0\r\n\r\n", "ProtocolError");
    fails(&"1".repeat(20_000), "malformed");
    let trailers = format!(
        "0\r\n{}",
        format!("T: {}\r\n", "v".repeat(10_000)).repeat(200)
    );
    fails(&trailers, "malformed");
}
