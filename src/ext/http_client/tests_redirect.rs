//! What a redirect asks again, seen from the server.

use super::engine::run_request;
use super::guard::Policy;

/// A 303 answers a HEAD with a place to ask again the same way: a GET would download the body.
#[test]
fn a_303_keeps_a_head_a_head() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = std::thread::spawn(move || {
        let answers = [
            format!(
                "HTTP/1.1 303 See Other\r\nLocation: http://127.0.0.1:{port}/b\r\nContent-Length: 0\r\n\r\n"
            ),
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n".to_string(),
        ];
        answers.map(|answer| {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let n = sock.read(&mut buf).unwrap();
            sock.write_all(answer.as_bytes()).unwrap();
            String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap()
                .to_string()
        })
    });
    let r = run_request(
        "HEAD",
        &format!("http://127.0.0.1:{port}/a"),
        &[],
        &[],
        5000,
        5,
        Policy::LOOPBACK,
    )
    .unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(
        seen.join().unwrap(),
        ["HEAD /a HTTP/1.1", "HEAD /b HTTP/1.1"]
    );
}
