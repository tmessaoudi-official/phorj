//! `Core.HttpClientModule` address guard: which resolved addresses the client refuses before it
//! connects. DEC-270's SSRF guard (private, link-local, metadata) and the refusal of this machine
//! (loopback and `0.0.0.0/8`, DEC-678, DEC-829), both on by default, plus the redirect policy.

use super::protocol::Url;

/// What one client allows: the three switches the `HttpClient` prelude carries into every request.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Policy {
    /// DEC-270 opt-out: `true` lets private, link-local and metadata addresses through.
    pub allow_private: bool,
    /// DEC-678 opt-out: `true` lets a loopback address through; `false` refuses this machine.
    pub allow_loopback: bool,
    /// DEC-745 (3a): `false` refuses a redirect whose target is not `https`.
    pub allow_insecure_redirects: bool,
}

impl Policy {
    /// The defaults of a fresh `HttpClient`: private addresses and this machine refused, any
    /// redirect followed.
    #[cfg(test)]
    pub(crate) const DEFAULT: Policy = Policy {
        allow_private: false,
        allow_loopback: false,
        allow_insecure_redirects: true,
    };
    /// What a test that talks to a server on this machine opts into, and nothing else.
    #[cfg(test)]
    pub(crate) const LOOPBACK: Policy = Policy {
        allow_loopback: true,
        ..Policy::DEFAULT
    };
}

/// The refusal for `ip` (reached as `addr`) under `policy`, or `None` when the client may connect.
/// Names the REQUESTED host, never the resolved IP: echoing the private address a name resolved to
/// would be a small internal-DNS oracle for an attacker-supplied URL.
pub(crate) fn refusal(ip: std::net::IpAddr, addr: &str, policy: Policy) -> Option<String> {
    if !policy.allow_loopback && is_this_machine(ip) {
        return Some(format!(
            "<<BlockedAddressError>>Core.HttpClientModule: refusing to connect to `{addr}` — it resolves to \
             this machine (a loopback or unspecified address); pass `.allowLoopback(true)` to permit it"
        ));
    }
    if !policy.allow_private && is_blocked_ip(ip) {
        return Some(format!(
            "<<BlockedAddressError>>Core.HttpClientModule: refusing to connect to `{addr}` — it resolves to a \
             private, link-local, or metadata address (SSRF guard); pass `.allowPrivateHosts(true)` to permit it"
        ));
    }
    None
}

/// The refusal of a redirect to `next` under `policy` (DEC-745 (3a)), or `None` to follow it.
/// The target is named by scheme, host and port only: the rest of a `Location` is the server's text.
pub(crate) fn redirect_refusal(next: &Url, policy: Policy) -> Option<String> {
    if policy.allow_insecure_redirects || next.https {
        return None;
    }
    Some(format!(
        "<<InsecureRedirectError>>Core.HttpClientModule: refusing a redirect to `http://{}:{}` — it is not \
         https and the client was built with `.allowInsecureRedirects(false)`",
        next.host, next.port
    ))
}

/// Does this resolved address reach THIS machine? Loopback (127.0.0.0/8, `::1`) and "this network"
/// (0.0.0.0/8, `::`: a connect to the unspecified address goes to the local host), including every IPv6 form that
/// embeds such an IPv4 address (`::ffff:127.0.0.1`, …), decoded as `is_blocked_ip` decodes them. The
/// machine's other addresses (a LAN or public interface) are not known here: a LAN one is private and
/// refused by the SSRF guard; a public one is not refused (KNOWN_ISSUES HTTP-LOOPBACK-OWN-PUBLIC-IP).
pub(crate) fn is_this_machine(ip: std::net::IpAddr) -> bool {
    let v4 = |a: std::net::Ipv4Addr| a.is_loopback() || a.octets()[0] == 0;
    match ip {
        std::net::IpAddr::V4(a) => v4(a),
        std::net::IpAddr::V6(a) => match embedded_v4(a) {
            Some(e) => v4(e),
            None => a.is_loopback() || a.is_unspecified(),
        },
    }
}

/// SSRF guard (DEC-270, refined): is this resolved address one the client must REFUSE by default?
/// Blocked: RFC1918 private (10/8, 172.16/12, 192.168/16), CGNAT/shared 100.64/10 (RFC 6598 — holds
/// e.g. Alibaba metadata 100.100.100.200), IETF-assignments 192.0.0.0/24 (a documented metadata/SSRF
/// range), link-local 169.254/16 (INCLUDING the cloud-metadata endpoint 169.254.169.254), the
/// unspecified `0.0.0.0/8`/`::`, IPv4 broadcast, IPv6 ULA (fc00::/7), IPv6 link-local (fe80::/10), the
/// deprecated site-local fec0::/10 and the local-use NAT64 prefix 64:ff9b:1::/48 (RFC 8215).
/// Not blocked HERE: loopback (127.0.0.0/8, `::1`), which has its own switch ([`is_this_machine`]).
/// Every IPv6 form that EMBEDS an IPv4 address — IPv4-mapped `::ffff:a.b.c.d`, IPv4-translated
/// `::ffff:0:a.b.c.d`, IPv4-compatible `::a.b.c.d`, 6to4 `2002:AABB:CCDD::`, NAT64 `64:ff9b::a.b.c.d` —
/// is decoded and re-checked as its embedded v4, so a private target can't be smuggled through an IPv6
/// literal (the NAT64/DNS64 bypass).
/// The opt-in `HttpClient.allowPrivateHosts(true)` bypasses this deliberately.
pub(crate) fn is_blocked_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_blocked_v4(v4),
        std::net::IpAddr::V6(v6) => match embedded_v4(v6) {
            Some(v4) => is_blocked_v4(v4),
            None => is_blocked_v6(v6),
        },
    }
}

/// The IPv4 address embedded in an IPv6 address, for every well-known embedding an SSRF check must see
/// through: IPv4-mapped (`::ffff:0:0/96`), IPv4-translated (`::ffff:0:0:0/96`, RFC 7915's SIIT form),
/// IPv4-compatible (`::/96`, deprecated but cheap to cover),
/// 6to4 (`2002::/16` — bytes 2-3-4-5 are the v4), and NAT64 (`64:ff9b::/96`). `None` = not an
/// IPv4-embedding form (a genuine IPv6 address → `is_blocked_v6`).
fn embedded_v4(a: std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    if let Some(m) = a.to_ipv4_mapped() {
        return Some(m); // ::ffff:a.b.c.d
    }
    let seg = a.segments();
    let v4 = |hi: u16, lo: u16| {
        let ([a, b], [c, d]) = (hi.to_be_bytes(), lo.to_be_bytes());
        Some(std::net::Ipv4Addr::new(a, b, c, d))
    };
    // 6to4 2002:AABB:CCDD::/48 — the v4 is segments 1..3.
    if seg[0] == 0x2002 {
        return v4(seg[1], seg[2]);
    }
    // NAT64 64:ff9b::/96 and translated ::ffff:0:0:0/96 — the v4 is the low 32 bits (segments 6..8).
    if seg[..6] == [0x0064, 0xff9b, 0, 0, 0, 0] || seg[..6] == [0, 0, 0, 0, 0xffff, 0] {
        return v4(seg[6], seg[7]);
    }
    // IPv4-compatible ::a.b.c.d — high 96 bits zero, low 32 nonzero (`::` and `::1` are handled as
    // unspecified/loopback elsewhere; exclude them so they aren't re-read as 0.0.0.x).
    if seg[..6] == [0; 6] && (seg[6] != 0 || seg[7] > 1) {
        return v4(seg[6], seg[7]);
    }
    None
}

fn is_blocked_v4(a: std::net::Ipv4Addr) -> bool {
    if a.is_loopback() {
        return false; // 127.0.0.0/8 — the loopback switch decides
    }
    let o = a.octets();
    let cgnat = o[0] == 100 && (64..=127).contains(&o[1]); // 100.64.0.0/10 (RFC 6598)
    let ietf_assign = o[0] == 192 && o[1] == 0 && o[2] == 0; // 192.0.0.0/24 (incl. 192.0.0.192)
    a.is_private()
        || a.is_link_local()
        || o[0] == 0 // 0.0.0.0/8, "this network"
        || a.is_broadcast()
        || cgnat
        || ietf_assign
}

fn is_blocked_v6(a: std::net::Ipv6Addr) -> bool {
    if a.is_loopback() {
        return false; // ::1 — the loopback switch decides
    }
    if a.is_unspecified() {
        return true; // ::
    }
    let seg = a.segments();
    let ula = (seg[0] >> 8) as u8 & 0xfe == 0xfc; // fc00::/7
    let link_local = seg[0] & 0xffc0 == 0xfe80; // fe80::/10
    let site_local = seg[0] & 0xffc0 == 0xfec0; // fec0::/10
    let nat64_local = seg[..3] == [0x0064, 0xff9b, 1]; // 64:ff9b:1::/48
    ula || link_local || site_local || nat64_local
}
