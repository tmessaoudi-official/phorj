//! Which URLs the client takes, and where a redirect leads.

use super::url::{parse_url, resolve_location};

/// A host two readers of the URL could take for different ones is no host.
#[test]
fn only_a_plain_host_and_port_are_taken() {
    for url in [
        "http://good.example\\.evil.example/",
        "http://good.example%2eevil.example/",
        "http://good.example;evil.example/",
        "http://a,b/",
        "http://é.example/",
        "http://h:+80/",
        "http://h:-1/",
        "http://h:/",
        "http://h:80:90/",
        "http://[::1/",
        "http://[::1]x/",
        "http://[127.0.0.1]/",
        "http://[::1%25eth0]/",
        "http://[]/",
        "http:/h/",
        "http:h",
    ] {
        let got = parse_url(url);
        assert!(
            got.is_err_and(|e| e.contains("<<InvalidUrlError>>")),
            "{url}"
        );
    }
}

/// A fragment is for the reader of the page; the server never sees it.
#[test]
fn a_fragment_is_not_sent() {
    for (url, host, target) in [
        ("http://h/a?b=1#c?d/e", "h", "/a?b=1"),
        ("http://h#/@evil.example", "h", "/"),
        ("HTTP://h?q#f", "h", "/?q"),
        ("hTTps://h/#", "h", "/"),
    ] {
        let u = parse_url(url).unwrap();
        assert_eq!(
            (u.host.as_str(), u.target.as_str()),
            (host, target),
            "{url}"
        );
    }
    assert!(parse_url("HTTPS://h").unwrap().https);
}

/// The examples of RFC 3986, 5.4, as far as they concern http.
#[test]
fn a_location_is_resolved_as_the_rfc_says() {
    let cur = parse_url("http://a/b/c/d;p?q=/x/y").unwrap();
    for (location, target) in [
        ("g", "/b/c/g"),
        ("./g", "/b/c/g"),
        ("g/", "/b/c/g/"),
        ("/g", "/g"),
        ("?y", "/b/c/d;p?y"),
        ("g?y", "/b/c/g?y"),
        ("#s", "/b/c/d;p?q=/x/y"),
        ("g#s", "/b/c/g"),
        ("g?y#s", "/b/c/g?y"),
        (";x", "/b/c/;x"),
        ("", "/b/c/d;p?q=/x/y"),
        (".", "/b/c/"),
        ("./", "/b/c/"),
        ("..", "/b/"),
        ("../", "/b/"),
        ("../g", "/b/g"),
        ("../..", "/"),
        ("../../g", "/g"),
        ("../../../g", "/g"),
        ("/./g", "/g"),
        ("/../g", "/g"),
        ("g.", "/b/c/g."),
        ("..g", "/b/c/..g"),
        ("./g/.", "/b/c/g/"),
        ("g/../h", "/b/c/h"),
        ("g?y/../x", "/b/c/g?y/../x"),
        ("a/b:c", "/b/c/a/b:c"),
    ] {
        let to = resolve_location(&cur, location).unwrap();
        assert_eq!(to.target, target, "{location:?}");
        assert_eq!((to.host.as_str(), to.port), ("a", 80), "{location:?}");
    }
    let to = resolve_location(&cur, "HTTPS://other/x").unwrap();
    assert_eq!((to.host.as_str(), to.https), ("other", true));
    for location in ["ftp://h/x", "javascript:alert(1)", "g:h", "http:g"] {
        assert!(resolve_location(&cur, location).is_err(), "{location}");
    }
}
