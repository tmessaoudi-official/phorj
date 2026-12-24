//! Guard tests for the docroot static layer (`static_files.rs`). The site is built the way `phg serve <DIR>`
//! sees it (`resolve_site_dir`), inside a directory whose own path has a dot component, so every check is
//! made relative to the canonical docroot, never to the absolute path.

use super::{resolve_site_dir, try_static};
use std::path::{Path, PathBuf};

fn site() -> (PathBuf, PathBuf) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = std::env::temp_dir()
        .join(format!(".phorj-static-{}-{nanos}", std::process::id()))
        .join("site");
    let public = base.join("public");
    std::fs::create_dir_all(public.join(".git")).unwrap();
    std::fs::write(public.join("index.phg"), "SECRET-SOURCE").unwrap();
    std::fs::write(public.join("Other.PHG"), "SECRET-UPPER").unwrap();
    std::fs::write(public.join(".env"), "SECRET-ENV").unwrap();
    std::fs::write(public.join(".git").join("config"), "SECRET-GIT").unwrap();
    std::fs::write(public.join("a.txt"), "hello").unwrap();
    (base, public)
}

/// A file OUTSIDE the docroot in a directory with no dot component anywhere in its path, so only the
/// containment guard can refuse a symlink to it (a dot in the path would trip the dot guard first).
#[cfg(unix)]
fn outside_file() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("phorj-static-out-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("outside");
    std::fs::write(&file, "SECRET-OUTSIDE").unwrap();
    assert!(file
        .components()
        .all(|c| !c.as_os_str().to_string_lossy().starts_with('.')));
    file
}

fn get(root: &Path, path: &str) -> Option<(u16, String)> {
    let raw = format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n");
    let resp = try_static(root, raw.as_bytes())?;
    let text = String::from_utf8_lossy(&resp).into_owned();
    let status = text
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some((status, text))
}

#[cfg(unix)]
#[test]
fn a_symlink_never_serves_source_or_a_dotfile() {
    use std::os::unix::fs::symlink;
    let (base, public) = site();
    symlink("index.phg", public.join("leak.txt")).unwrap();
    symlink("Other.PHG", public.join("upper.txt")).unwrap();
    symlink(".env", public.join("env.txt")).unwrap();
    symlink(".git", public.join("g")).unwrap();
    symlink("a.txt", public.join("alias.txt")).unwrap();
    let outside = outside_file();
    symlink(&outside, public.join("out.txt")).unwrap();
    let (root, _entry) = resolve_site_dir(&base).unwrap();
    // A symlink resolving to source or to a dot path: the same 404 as a direct `.phg` request.
    for p in [
        "/leak.txt",
        "/upper.txt",
        "/env.txt",
        "/g/config",
        "/out.txt",
    ] {
        let (status, text) = get(&root, p).unwrap_or_else(|| panic!("{p}: fell through"));
        assert_eq!(status, 404, "{p}: {text}");
        assert!(!text.contains("SECRET"), "{p} leaked: {text}");
    }
    // An ordinary file, directly or through a symlink that stays inside the docroot, is served.
    for p in ["/a.txt", "/alias.txt"] {
        let (status, text) = get(&root, p).unwrap_or_else(|| panic!("{p}: fell through"));
        assert_eq!(status, 200, "{p}: {text}");
        assert!(text.ends_with("hello"), "{p}: {text}");
    }
    let _ = std::fs::remove_dir_all(base.parent().unwrap());
    let _ = std::fs::remove_dir_all(outside.parent().unwrap());
}

#[test]
fn the_request_path_guards_still_hold() {
    let (base, _public) = site();
    let (root, _entry) = resolve_site_dir(&base).unwrap();
    let (status, text) = get(&root, "/index.phg").unwrap();
    assert_eq!(status, 404, "{text}");
    assert!(!text.contains("SECRET"));
    assert_eq!(get(&root, "/Other.PHG").map(|r| r.0), Some(404));
    // A `.phg` path that does not exist is still a 404, never the program: the request-path guard alone
    // decides it (the canonical-path guard needs a file to resolve).
    assert_eq!(get(&root, "/nope.phg").map(|r| r.0), Some(404));
    // A dot path in the request falls through to the program, which decides.
    assert!(get(&root, "/.env").is_none());
    assert!(get(&root, "/.git/config").is_none());
    let _ = std::fs::remove_dir_all(base.parent().unwrap());
}

/// `public/shop/` holds the files of the page `/shop`: the page itself is the program's to answer.
#[test]
fn a_directory_leaves_its_own_path_to_the_program() {
    let (base, public) = site();
    std::fs::create_dir_all(public.join("shop")).unwrap();
    std::fs::write(public.join("shop/logo.txt"), "logo").unwrap();
    let (root, _entry) = resolve_site_dir(&base).unwrap();
    assert!(get(&root, "/shop").is_none());
    assert!(get(&root, "/shop/").is_none());
    assert_eq!(get(&root, "/shop/logo.txt").map(|r| r.0), Some(200));
    assert_eq!(get(&root, "/shop/none.txt"), None);
    let _ = std::fs::remove_dir_all(base.parent().unwrap());
}

/// The status of `GET /a.txt` with the headers `more`.
fn asked_again(root: &Path, more: &str) -> u16 {
    let raw = format!("GET /a.txt HTTP/1.1\r\nHost: x\r\n{more}\r\n");
    let resp = try_static(root, raw.as_bytes()).unwrap();
    String::from_utf8_lossy(&resp[9..12]).parse().unwrap()
}

#[test]
fn a_held_copy_is_judged_by_its_tag_and_only_then_by_its_date() {
    let (base, public) = site();
    let (root, _entry) = resolve_site_dir(&base).unwrap();
    let text = get(&root, "/a.txt").unwrap().1;
    let value = |name: &str| {
        let line = text.split("\r\n").find_map(|l| l.strip_prefix(name));
        line.unwrap().to_string()
    };
    let (tag, date) = (value("ETag: "), value("Last-Modified: "));
    let since = format!("If-Modified-Since: {date}\r\n");
    for (more, want) in [
        (format!("If-None-Match: {tag}\r\n"), 304),
        (format!("If-None-Match: \"x\", W/{tag}\r\n"), 304),
        ("If-None-Match: *\r\n".to_string(), 304),
        (since.clone(), 304),
        (format!("If-None-Match: \"x\"\r\n{since}"), 200),
        (String::new(), 200),
    ] {
        assert_eq!(asked_again(&root, &more), want, "{more:?}");
    }
    // Written again with as many bytes: the tag of the old copy no longer holds, within a second too.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(public.join("a.txt"), "olleh").unwrap();
    let held = format!("If-None-Match: {tag}\r\n{since}");
    assert_eq!(asked_again(&root, &held), 200);
    // `HEAD` states the length of a body it does not carry.
    let head = try_static(&root, b"HEAD /a.txt HTTP/1.1\r\n\r\n").unwrap();
    let head = String::from_utf8(head).unwrap();
    assert!(
        head.contains("Content-Length: 5\r\n") && head.ends_with("nosniff\r\n\r\n"),
        "{head}"
    );
    let _ = std::fs::remove_dir_all(base.parent().unwrap());
}
