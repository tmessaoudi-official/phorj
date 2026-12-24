//! The timeout bounds the whole exchange, whatever the server does to stretch it.

use super::engine::run_request;
use super::guard::Policy;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

/// Answers one connection: `first` at once, then `drip` every 40 ms until the client goes.
fn dripping(first: &'static str, drip: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let _ = sock.read(&mut [0u8; 1024]); // what is asked does not matter
        let mut more = sock.write_all(first.as_bytes()).is_ok();
        for _ in 0..200 {
            if !more || drip.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
            more = sock.write_all(drip.as_bytes()).is_ok();
        }
    });
    port
}

/// The request ends at its timeout of 300 ms; the servers here would go on for 8 seconds.
#[track_caller]
fn ends_in_time(port: u16) {
    let t = Instant::now();
    let url = format!("http://127.0.0.1:{port}/");
    let e = run_request("GET", &url, &[], &[], 300, 80, Policy::LOOPBACK).unwrap_err();
    assert!(e.contains("<<TimeoutError>>"), "{e}");
    let took = t.elapsed();
    assert!(
        took >= Duration::from_millis(250) && took < Duration::from_millis(5_000),
        "{took:?}"
    );
}

#[test]
fn a_slow_answer_ends_at_the_timeout() {
    ends_in_time(dripping("", "H"));
    ends_in_time(dripping("HTTP/1.1 200 OK\r\n", "x: y\r\n"));
    ends_in_time(dripping(
        "HTTP/1.1 200 OK\r\nContent-Length: 9000\r\n\r\n",
        "a",
    ));
    ends_in_time(dripping("HTTP/1.1 200 OK\r\n\r\n", "a"));
    ends_in_time(dripping(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
        "1\r\na\r\n",
    ));
}

/// The hops of a redirect share it.
#[test]
fn redirects_share_the_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while let Ok((mut sock, _)) = listener.accept() {
            let _ = sock.read(&mut [0u8; 1024]); // what is asked does not matter
            std::thread::sleep(Duration::from_millis(100));
            let _ = sock
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n");
            // the client may be gone
        }
    });
    ends_in_time(port);
}

/// A body the server does not read fills the connection: sending it ends too.
#[test]
fn a_body_nobody_reads_ends_at_the_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let body = vec![b'a'; 64 << 20];
    let url = format!("http://127.0.0.1:{port}/");
    let e = run_request("POST", &url, &[], &body, 300, 0, Policy::LOOPBACK).unwrap_err();
    assert!(e.contains("<<TimeoutError>>"), "{e}");
    drop(listener);
}

/// The longest timeout a program can write is no deadline at all, not a fault.
#[test]
fn the_longest_timeout_is_accepted() {
    let port = dripping("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", "");
    let url = format!("http://127.0.0.1:{port}/");
    let max = i64::MAX.unsigned_abs();
    let r = run_request("GET", &url, &[], &[], max, 0, Policy::LOOPBACK).unwrap();
    assert_eq!(r.body, b"ok");
}
