//! What the client refuses: an address on this machine unless `.allowLoopback(true)` (DEC-678,
//! DEC-829), and with `.allowInsecureRedirects(false)` a redirect that is not `https` (DEC-745).
//! Each refusal must happen BEFORE the refused target is contacted: the target is a bare listener
//! with no server thread, and the test asks it afterwards (non-blocking `accept`) whether anyone
//! connected — a connection the client made sits in its backlog even though nobody served it.

use super::engine::run_request;
use super::guard::{is_blocked_ip, is_this_machine, redirect_refusal, Policy};
use super::protocol::parse_url;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, TcpListener};

const HTTPS_REDIRECTS_ONLY: Policy = Policy {
    allow_insecure_redirects: false,
    ..Policy::LOOPBACK
};

/// A listener nobody serves: `connected` says whether a client reached it.
struct Target(TcpListener);

impl Target {
    fn on(ip: &str) -> Target {
        let l = TcpListener::bind((ip, 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        Target(l)
    }
    fn port(&self) -> u16 {
        self.0.local_addr().unwrap().port()
    }
    fn connected(&self) -> bool {
        self.0.accept().is_ok()
    }
}

/// A served listener on `ip`: answers each of `responses` to one connection, in order.
fn serve(ip: &str, responses: Vec<Vec<u8>>) -> u16 {
    let listener = TcpListener::bind((ip, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for resp in responses {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let mut buf = [0u8; 8192];
            let _ = sock.read(&mut buf);
            let _ = sock.write_all(&resp);
        }
    });
    port
}

fn ok_response() -> Vec<u8> {
    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec()
}

fn redirect_to(location: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}

fn get(url: &str, policy: Policy) -> Result<u16, String> {
    run_request("GET", url, &[], &[], 500, 5, policy).map(|r| r.status)
}

#[test]
fn this_machine_is_loopback_and_unspecified_in_every_spelling() {
    for a in [
        "127.0.0.1",
        "127.9.9.9",
        "0.0.0.0",
        "0.1.2.3",
        "::1",
        "::",
        "::ffff:127.0.0.1",
        "::ffff:0.0.0.0",
        "::ffff:0:7f00:1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::",
    ] {
        let ip: IpAddr = a.parse().unwrap();
        assert!(is_this_machine(ip), "{a} reaches this machine");
    }
    for a in [
        "10.0.0.1",
        "192.168.1.1",
        "8.8.8.8",
        "169.254.169.254",
        "2606:4700::1111",
        "::ffff:8.8.8.8",
        "fe80::1",
    ] {
        let ip: IpAddr = a.parse().unwrap();
        assert!(!is_this_machine(ip), "{a} is not this machine");
    }
}

#[test]
fn a_loopback_url_is_refused_by_default_before_connecting() {
    let target = Target::on("127.0.0.1");
    let url = format!("http://127.0.0.1:{}/", target.port());
    let e = get(&url, Policy::DEFAULT).unwrap_err();
    assert!(e.starts_with("<<BlockedAddressError>>"), "{e}");
    assert!(e.contains("this machine"), "names why: {e}");
    assert!(e.contains(".allowLoopback(true)"), "names the way out: {e}");
    assert!(!target.connected(), "the refused target was contacted");
    // The opt-in reaches it: same URL, served this time.
    let port = serve("127.0.0.1", vec![ok_response()]);
    assert_eq!(
        get(&format!("http://127.0.0.1:{port}/"), Policy::LOOPBACK),
        Ok(200)
    );
    // It opens this machine only: `0.0.0.0/8` and a private address stay refused.
    for host in ["0.0.0.0", "0.1.2.3", "10.0.0.5"] {
        let e = get(&format!("http://{host}:1/"), Policy::LOOPBACK).unwrap_err();
        assert!(e.starts_with("<<BlockedAddressError>>"), "{host}: {e}");
    }
}

#[test]
fn the_loopback_refusal_holds_when_private_hosts_are_allowed() {
    // `allowPrivateHosts(true)` lifts the SSRF guard, which also covers `0.0.0.0`; the loopback
    // refusal is a separate switch and must still refuse both.
    let policy = Policy {
        allow_private: true,
        ..Policy::DEFAULT
    };
    let target = Target::on("127.0.0.1");
    let e = get(&format!("http://127.0.0.1:{}/", target.port()), policy).unwrap_err();
    assert!(e.contains("this machine"), "{e}");
    assert!(!target.connected(), "the refused target was contacted");
    let e = get("http://0.0.0.0:1/", policy).unwrap_err();
    assert!(
        e.contains("this machine"),
        "0.0.0.0 reaches this machine: {e}"
    );
}

/// This machine's address on its default route (no packet is sent: a UDP `connect` only picks the
/// route). `None` when there is none, or it is loopback.
fn interface_address() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

#[test]
fn a_redirect_to_loopback_is_refused_at_the_hop() {
    // The first URL must not be on loopback, or the first check alone would pass this test: serve
    // it on the machine's interface address (private, so the SSRF guard is lifted for it).
    let Some(ip) = interface_address() else {
        eprintln!("SKIP a_redirect_to_loopback_is_refused_at_the_hop: no non-loopback address");
        return;
    };
    let target = Target::on("127.0.0.1");
    let hop = format!("http://127.0.0.1:{}/", target.port());
    let first = serve(&ip, vec![redirect_to(&hop), redirect_to(&hop)]);
    let policy = Policy {
        allow_private: true,
        ..Policy::DEFAULT
    };
    let e = get(&format!("http://{ip}:{first}/"), policy).unwrap_err();
    assert!(e.starts_with("<<BlockedAddressError>>"), "{e}");
    assert!(e.contains("this machine"), "{e}");
    assert!(!target.connected(), "the hop was contacted");
    // Control: with loopback allowed the same hop is followed and reaches the target.
    let served = serve("127.0.0.1", vec![ok_response()]);
    let first = serve(
        &ip,
        vec![redirect_to(&format!("http://127.0.0.1:{served}/"))],
    );
    let allowed = Policy {
        allow_private: true,
        ..Policy::LOOPBACK
    };
    assert_eq!(get(&format!("http://{ip}:{first}/"), allowed), Ok(200));
}

#[test]
fn a_redirect_that_is_not_https_is_refused_before_it_is_followed() {
    let target = Target::on("127.0.0.1");
    let hop = format!("http://127.0.0.1:{}/next", target.port());
    let first = serve("127.0.0.1", vec![redirect_to(&hop)]);
    let e = get(&format!("http://127.0.0.1:{first}/"), HTTPS_REDIRECTS_ONLY).unwrap_err();
    assert!(e.starts_with("<<InsecureRedirectError>>"), "{e}");
    assert!(!target.connected(), "the insecure hop was contacted");
    // Without the option it is followed.
    let served = serve("127.0.0.1", vec![ok_response()]);
    let first = serve(
        "127.0.0.1",
        vec![redirect_to(&format!("http://127.0.0.1:{served}/"))],
    );
    assert_eq!(
        get(&format!("http://127.0.0.1:{first}/"), Policy::LOOPBACK),
        Ok(200)
    );
}

#[test]
fn the_redirect_rule_refuses_every_non_https_target_and_nothing_else() {
    let https = parse_url("https://example.com/a").unwrap();
    let http = parse_url("http://example.com/a").unwrap();
    assert!(redirect_refusal(&https, HTTPS_REDIRECTS_ONLY).is_none());
    let e = redirect_refusal(&http, HTTPS_REDIRECTS_ONLY).expect("an http target is refused");
    assert!(e.starts_with("<<InsecureRedirectError>>"), "{e}");
    assert!(e.contains("http://example.com"), "names the target: {e}");
    assert!(redirect_refusal(&http, Policy::DEFAULT).is_none());
}

#[test]
fn redirects_zero_still_reports_too_many_redirects() {
    // DEC-745 left `redirects(0)` alone: the cap answers before the redirect rule.
    let first = serve("127.0.0.1", vec![redirect_to("http://127.0.0.1:1/")]);
    let e = run_request(
        "GET",
        &format!("http://127.0.0.1:{first}/"),
        &[],
        &[],
        500,
        0,
        HTTPS_REDIRECTS_ONLY,
    )
    .unwrap_err();
    assert!(e.starts_with("<<TooManyRedirectsError>>"), "{e}");
}

#[test]
fn is_blocked_ip_blocks_private_link_local_metadata_and_allows_public() {
    use std::net::IpAddr;
    let b = |s: &str| is_blocked_ip(s.parse::<IpAddr>().unwrap());
    // BLOCKED — the SSRF-exfiltration targets:
    assert!(b("169.254.169.254"), "cloud metadata endpoint"); // the headline threat
    assert!(b("169.254.1.1"), "link-local");
    assert!(b("10.0.0.5"), "RFC1918 10/8");
    assert!(b("172.16.5.4"), "RFC1918 172.16/12");
    assert!(b("192.168.1.1"), "RFC1918 192.168/16");
    assert!(b("0.0.0.0"), "unspecified");
    assert!(b("255.255.255.255"), "broadcast");
    assert!(b("fc00::1"), "IPv6 ULA");
    assert!(b("fe80::1"), "IPv6 link-local");
    assert!(b("::"), "IPv6 unspecified");
    assert!(b("0.1.2.3"), "this network 0.0.0.0/8");
    assert!(b("fec0::1"), "IPv6 site-local");
    assert!(b("64:ff9b:1::a00:5"), "local-use NAT64 prefix");
    assert!(b("::ffff:0:a9fe:a9fe"), "IPv4-translated metadata");
    assert!(
        b("::ffff:169.254.169.254"),
        "IPv4-mapped metadata must not slip through"
    );
    assert!(b("::ffff:10.0.0.1"), "IPv4-mapped private");
    assert!(b("100.64.0.1"), "CGNAT/shared 100.64/10");
    assert!(b("100.100.100.200"), "Alibaba metadata (in 100.64/10)");
    assert!(
        b("192.0.0.192"),
        "IETF-assignments 192.0.0.0/24 metadata target"
    );
    assert!(b("2002:a9fe:a9fe::"), "6to4 embedding 169.254.169.254");
    assert!(b("2002:0a00:0005::"), "6to4 embedding 10.0.0.5");
    assert!(
        b("64:ff9b::a9fe:a9fe"),
        "NAT64 embedding 169.254.169.254 (DNS64 bypass)"
    );
    assert!(b("64:ff9b::0a00:0001"), "NAT64 embedding 10.0.0.1");
    assert!(
        b("::a9fe:a9fe"),
        "IPv4-compatible embedding 169.254.169.254"
    );
    // NOT THIS GUARD'S — loopback has its own switch (`is_this_machine`):
    assert!(!b("127.0.0.1"), "loopback");
    assert!(!b("127.5.5.5"), "loopback /8");
    assert!(!b("::1"), "IPv6 loopback");
    assert!(!b("::ffff:127.0.0.1"), "IPv4-mapped loopback");
    // ALLOWED — genuine public addresses:
    assert!(!b("93.184.216.34"), "public (example.com) allowed");
    assert!(!b("8.8.8.8"), "public allowed");
    assert!(
        !b("2606:2800:220:1:248:1893:25c8:1946"),
        "public IPv6 allowed"
    );
    // OVER-BLOCK guards (pin the widened bounds so a future "simplify to a blanket block" regresses):
    assert!(!b("100.0.0.1"), "100.0/… is public, below CGNAT 100.64/10");
    assert!(
        !b("100.128.0.1"),
        "100.128/… is public, above CGNAT 100.64/10"
    );
    assert!(
        !b("192.0.2.1"),
        "192.0.2/24 TEST-NET is not the blocked 192.0.0/24"
    );
    assert!(!b("1.0.0.1"), "1.0/… is public, above 0.0.0.0/8");
    assert!(!b("::ffff:0:808:808"), "IPv4-translated public 8.8.8.8");
    assert!(!b("64:ff9b::808:808"), "NAT64 embedding public 8.8.8.8");
    assert!(
        !b("2002:5db8:d822::"),
        "6to4 embedding PUBLIC 93.184.216.34 must stay allowed (not a blanket 2002::/16 block)"
    );
}
