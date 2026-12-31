//! Unit tests for the `Core.Native.Http` wire natives (DEC-331 slice 2) — decode edge cases,
//! multipart acceptance (small / spill / over-cap / malformed), and the spill store.
use super::{
    parse_multipart, parse_query, part_value, MAX_FIELDS, MULTIPART_MAX_PARTS, SPILL_THRESHOLD,
};
use crate::value::{HKey, Value};
use std::rc::Rc;
use std::time::{Duration, Instant};

fn pairs(s: &str) -> Vec<(String, Vec<String>)> {
    let Value::Map(bag) = parse_query(s).unwrap().into_value() else {
        panic!("a bag is a map");
    };
    let values = |held: &Value| match held {
        Value::List(xs) => xs.iter().map(|v| v.as_display().unwrap()).collect(),
        v => panic!("a bag holds lists, not {v:?}"),
    };
    let key = |k: &HKey| k.to_value().as_display().unwrap();
    bag.iter().map(|(k, v)| (key(k), values(v))).collect()
}

#[test]
fn query_first_wins_order_and_dup_accumulation() {
    let p = pairs("b=1&a=2&b=3&c&a=4");
    assert_eq!(
        p,
        vec![
            ("b".into(), vec!["1".into(), "3".into()]),
            ("a".into(), vec!["2".into(), "4".into()]),
            ("c".into(), vec![String::new()]),
        ]
    );
}

/// The keys are looked at one by one while they are few and found by a table after that: both see the same.
#[test]
fn a_key_is_found_again_however_many_there_are() {
    for n in 1..=20 {
        let query: String = (0..3 * n).map(|i| format!("k{}={i}&", i % n)).collect();
        let want: Vec<_> = (0..n)
            .map(|k| {
                (
                    format!("k{k}"),
                    [k, k + n, k + 2 * n].map(|v| v.to_string()).to_vec(),
                )
            })
            .collect();
        assert_eq!(pairs(&query), want, "{n} keys");
    }
}

#[test]
fn query_form_decoding_edges() {
    // '+' → space; %XX; value keeps everything after the FIRST '='.
    assert_eq!(
        pairs("q=a+b%21&eq=x=y"),
        vec![
            ("q".into(), vec!["a b!".into()]),
            ("eq".into(), vec!["x=y".into()]),
        ]
    );
    // Invalid/truncated escapes stay literal; %00 decodes to NUL (data, not an error).
    assert_eq!(pairs("k=%zz%2"), vec![("k".into(), vec!["%zz%2".into()])]);
    assert_eq!(pairs("n=%00x"), vec![("n".into(), vec!["\u{0}x".into()])]);
    // A component whose decoded bytes are invalid UTF-8 falls back to the UNDECODED original.
    assert_eq!(pairs("k=%ff"), vec![("k".into(), vec!["%ff".into()])]);
    // Dots and spaces in KEYS survive (the parse_str-mangling this parser exists to avoid).
    assert_eq!(
        pairs("a.b=1&c+d=2"),
        vec![
            ("a.b".into(), vec!["1".into()]),
            ("c d".into(), vec!["2".into()]),
        ]
    );
}

fn field(v: &Value, name: &str) -> Value {
    match v {
        Value::Instance(i) => i.get_field(name).expect("field present"),
        other => panic!("expected MultipartPart instance, got {}", other.type_name()),
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Str(s) => s.as_str().to_string(),
        Value::Bytes(b) => String::from_utf8(b.as_ref().clone()).expect("utf8 fixture"),
        other => panic!("unexpected {}", other.type_name()),
    }
}

const SMALL: &[u8] = b"--B\r\ncontent-disposition: form-data; name=\"note\"\r\n\r\nhello\r\n--B\r\nContent-Disposition: form-data; name=\"avatar\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n\x01\x02\r\n--B--";

#[test]
fn multipart_small_inline_parts() {
    let parts = parse_multipart(SMALL, "B").expect("well-formed");
    let parts: Vec<Value> = parts.into_iter().map(part_value).collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(text(&field(&parts[0], "name")), "note");
    assert_eq!(text(&field(&parts[0], "fileName")), "");
    assert_eq!(text(&field(&parts[0], "content")), "hello");
    assert_eq!(text(&field(&parts[1], "name")), "avatar");
    assert_eq!(text(&field(&parts[1], "fileName")), "a.bin");
    assert_eq!(
        text(&field(&parts[1], "contentType")),
        "application/octet-stream"
    );
    match field(&parts[1], "content") {
        Value::Bytes(b) => assert_eq!(b.as_ref(), &vec![1u8, 2u8]),
        other => panic!("bytes expected, got {}", other.type_name()),
    }
}

#[test]
fn multipart_filename_is_never_misread_as_name() {
    // `filename="…"` contains the substring `name="…"` — the boundary guard in quoted_param keeps
    // a name-less part malformed instead of adopting its filename as the field name.
    let body = b"--B\r\nContent-Disposition: form-data; filename=\"evil.bin\"\r\n\r\nx\r\n--B--";
    assert!(parse_multipart(body, "B").is_none());
}

#[test]
fn multipart_malformed_shapes_are_none() {
    assert!(parse_multipart(b"no boundary here", "B").is_none());
    assert!(parse_multipart(
        b"--B\r\nContent-Disposition: form-data\r\n\r\nx\r\n--B--",
        "B"
    )
    .is_none()); // no name=
    assert!(parse_multipart(
        b"--B\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\nunterminated",
        "B"
    )
    .is_none());
    assert!(parse_multipart(SMALL, "").is_none());
}

#[test]
fn multipart_part_count_over_cap_is_malformed() {
    let mut body = Vec::new();
    for i in 0..=MULTIPART_MAX_PARTS {
        body.extend_from_slice(
            format!("--B\r\nContent-Disposition: form-data; name=\"f{i}\"\r\n\r\nv\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(b"--B--");
    assert!(parse_multipart(&body, "B").is_none());
    // Exactly at the cap stays well-formed.
    let mut ok = Vec::new();
    for i in 0..MULTIPART_MAX_PARTS {
        ok.extend_from_slice(
            format!("--B\r\nContent-Disposition: form-data; name=\"f{i}\"\r\n\r\nv\r\n").as_bytes(),
        );
    }
    ok.extend_from_slice(b"--B--");
    assert_eq!(
        parse_multipart(&ok, "B").expect("at cap").len(),
        MULTIPART_MAX_PARTS
    );
}

#[test]
fn stash_body_thresholds_and_spill_round_trip() {
    // -1 inline at/below the threshold; a real handle above it; -2 over the body cap.
    assert_eq!(
        super::native_stash_for_tests(&vec![0u8; SPILL_THRESHOLD]).expect("ok"),
        -1
    );
    let big = vec![0xABu8; SPILL_THRESHOLD + 1];
    let h1 = super::native_stash_for_tests(&big).expect("spill ok");
    let h2 = super::native_stash_for_tests(&vec![1u8; SPILL_THRESHOLD + 2]).expect("ok");
    assert!(h1 >= 0);
    assert_eq!(h2, h1 + 1, "handles are sequential per thread");
    assert_eq!(super::native_read_spill_for_tests(h1).expect("read"), big);
    assert!(super::native_read_spill_for_tests(9999).is_err());
    // The over-cap probe would allocate >8MiB — cheap enough, and it pins the -2 contract.
    assert_eq!(
        super::native_stash_for_tests(&vec![0u8; super::DEFAULT_MAX_BODY_SIZE + 1]).expect("ok"),
        -2
    );
}

#[test]
fn canonical_fault_strings_are_pinned_to_the_spec() {
    // Spec §5 fixes these exact strings at build (Invariant 4 single-sourcing). They become
    // runtime-reachable in slice 3's lazy mode; this pin keeps them from drifting until then.
    assert_eq!(
        super::FAULT_BODY_TOO_LARGE,
        "request body exceeds maxBodySize"
    );
    assert_eq!(super::FAULT_MALFORMED_MULTIPART, "malformed multipart body");
}

/// Drive the DEC-338 `parseRequest` native directly (fast, oracle-independent — the 3-leg
/// byte-identity gate is the differential `rich_request*` tests + the example glob; this pins the
/// Rust native's own graph so a regression is caught in the fast pre-commit tier).
fn parse_req(raw: &[u8]) -> Value {
    let mut out = String::new();
    super::native_parse_request(&[Value::Bytes(std::rc::Rc::new(raw.to_vec()))], &mut out)
        .expect("parseRequest never faults on wire input")
}

/// First value for `key` in a bag's `Map<string, List<string>>` `data` field.
fn bag_first(bag: &Value, key: &str) -> Option<String> {
    let Value::Map(entries) = field(bag, "data") else {
        panic!("bag.data is not a Map");
    };
    entries.iter().find_map(|(k, v)| match (k, v) {
        (crate::value::HKey::Str(s), Value::List(items)) if s.as_str() == key => {
            items.first().map(text)
        }
        _ => None,
    })
}

/// Count of values under `key` in a bag's `data` map (0 if absent).
fn bag_count(bag: &Value, key: &str) -> usize {
    let Value::Map(entries) = field(bag, "data") else {
        return 0;
    };
    entries
        .iter()
        .find_map(|(k, v)| match (k, v) {
            (crate::value::HKey::Str(s), Value::List(items)) if s.as_str() == key => {
                Some(items.len())
            }
            _ => None,
        })
        .unwrap_or(0)
}

#[test]
fn parse_request_builds_the_expected_bag_graph() {
    let req =
        parse_req(b"GET /s?q=hi&tag=a&tag=b HTTP/1.1\r\nHost: example\r\nCookie: sid=42\r\n\r\n");
    assert_eq!(text(&field(&req, "method")), "GET");
    assert_eq!(text(&field(&req, "path")), "/s");
    assert_eq!(text(&field(&req, "rawTarget")), "/s?q=hi&tag=a&tag=b");
    let query = field(&req, "query");
    assert_eq!(bag_first(&query, "q").as_deref(), Some("hi"));
    assert_eq!(bag_count(&query, "tag"), 2); // first-wins key, duplicate values appended
                                             // Header keys are lowercased (case-INSENSITIVE bag).
    assert_eq!(
        bag_first(&field(&req, "headers"), "host").as_deref(),
        Some("example")
    );
    // Cookies: FIRST `=` split, names case-SENSITIVE, value verbatim.
    assert_eq!(
        bag_first(&field(&req, "cookies"), "sid").as_deref(),
        Some("42")
    );
}

#[test]
fn parse_request_urlencoded_form_body() {
    let req = parse_req(
        b"POST /f HTTP/1.1\r\nContent-Type: application/x-www-form-urlencoded\r\n\r\nname=ada&name=bob&x=1",
    );
    let form = field(&req, "form");
    assert_eq!(bag_count(&form, "name"), 2);
    assert_eq!(bag_first(&form, "x").as_deref(), Some("1"));
}

/// What is used again for the next request stays only where it is small: a large request, and one that the program can
/// have put something in, are freed when the program is done with them.
#[test]
fn only_a_small_request_stays_for_the_next_one() {
    let holders = |target: &str, reads: &[&str]| {
        let raw = Rc::new(format!("GET {target} HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes());
        let request = super::request::parse_request(&raw).unwrap().unwrap();
        for name in reads {
            if let Value::Instance(bag) = field(&request, name) {
                assert!(*name == "body" || bag.get_field("data").is_some());
            }
        }
        drop(request);
        Rc::strong_count(&raw) - 1
    };
    let large = format!("/s?a={}", "x".repeat(5_000));
    assert_eq!(holders("/s?a=1", &["query", "headers", "cookies"]), 1);
    assert_eq!(holders(&large, &["query", "headers", "cookies"]), 0);
    assert_eq!(holders("/s?a=1", &["attributes"]), 0);
    assert_eq!(holders("/s?a=1", &["body"]), 0);
    assert_eq!(holders(&large, &[]), 0);
    // A large one does not take the place of a small one for good.
    assert_eq!(holders("/s", &[]), 1);
}

/// The object of a small request serves the next one, which shows nothing of the one before.
#[test]
fn a_request_shows_nothing_of_the_one_before() {
    let told = |request: &Value| -> Vec<String> {
        let name = |name: &&str| !["attributes", "body"].contains(name);
        let names = super::request::REQUEST_FIELDS.iter().filter(|n| name(n));
        let shown = |name: &&str| match field(request, name) {
            Value::Instance(bag) => format!("{name} {:?}", bag.get_field("data")),
            v => format!("{name} {v:?}"),
        };
        names.map(shown).collect()
    };
    let at = |request: &Value| match request {
        Value::Instance(object) => Rc::as_ptr(object),
        v => panic!("no request: {v:?}"),
    };
    let first = parse_req(b"GET /a?q=one HTTP/1.1\r\nHost: a\r\nCookie: sid=secret\r\n\r\n");
    let (before, place) = (told(&first), at(&first));
    drop(first);
    const NEXT: &[u8] = b"PUT /b?p=two HTTP/1.1\r\nHost: b\r\nX-N: 1\r\n\r\n";
    let next = parse_req(NEXT);
    assert_eq!(at(&next), place, "the object is used again");
    // Another thread has no object to use again.
    let alone = std::thread::spawn(move || told(&parse_req(NEXT)))
        .join()
        .unwrap();
    assert_eq!(told(&next), alone);
    assert!(before.join(" ").contains("secret") && !alone.join(" ").contains("secret"));
}

#[test]
fn parse_request_null_on_malformed() {
    // No CRLFCRLF head/body separator → null (the eager D8a contract, never a fault).
    assert!(matches!(
        parse_req(b"garbage without a header terminator"),
        Value::Null
    ));
    // Head present but the request line has <2 tokens.
    assert!(matches!(parse_req(b"GET\r\nHost: x\r\n\r\n"), Value::Null));
    // Empty head (raw opens with the separator).
    assert!(matches!(parse_req(b"\r\n\r\n"), Value::Null));
}

#[test]
fn rich_request_example_fixture_never_spills() {
    // Panel guardrail (Inv 10): the differential example must stay under the spill threshold so
    // the 3-leg run never touches the filesystem. Guarded here against fixture growth.
    let src = std::fs::read("examples/web/rich_request.phg").expect("example exists");
    assert!(
        src.len() < SPILL_THRESHOLD,
        "examples/web/rich_request.phg must stay below SPILL_THRESHOLD ({SPILL_THRESHOLD}B) so its \
         inline bodies can never spill"
    );
}

/// The time to read a query grows with its length, not with the square of its keys: at 200 000 distinct
/// keys the square is 2e10 comparisons, minutes in this build.
#[test]
fn a_query_of_many_keys_is_read_in_linear_time() {
    let query: String = (0..200_000).map(|i| format!("key{i}=v&")).collect();
    let start = Instant::now();
    let pairs = pairs(&format!("{query}key7=w"));
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(pairs.len(), 200_000);
    assert_eq!(pairs[7], ("key7".into(), vec!["v".into(), "w".into()]));
}

/// Whether `Request.parse` takes `head` and `body`.
fn parses(head: &str, body: &str) -> bool {
    let raw = format!("{head}\r\n\r\n{body}").into_bytes();
    let got = super::native_parse_request(&[Value::Bytes(raw.into())], &mut String::new());
    !matches!(got.unwrap(), Value::Null)
}

/// The number of pairs a request brings is bounded, wherever it brings them.
#[test]
fn a_request_of_too_many_pairs_is_malformed() {
    const FORM: &str = "Content-Type: application/x-www-form-urlencoded";
    for (n, want) in [(MAX_FIELDS, true), (MAX_FIELDS + 1, false)] {
        let (query, cookies) = ("&a".repeat(n), ";a".repeat(n));
        let get = |more: &str| format!("GET / HTTP/1.1\r\nHost: x{more}");
        assert_eq!(parses(&format!("GET /?{query} HTTP/1.1"), ""), want);
        assert_eq!(parses(&get(&format!("\r\nCookie: {cookies}")), ""), want);
        assert_eq!(parses(&get(&"\r\nA: b".repeat(n - 1)), ""), want);
        assert_eq!(parses(&format!("POST / HTTP/1.1\r\n{FORM}"), &query), want);
        // Text that is not a form is no list of pairs.
        assert!(parses(
            "POST / HTTP/1.1\r\nContent-Type: text/plain",
            &query
        ));
    }
}
