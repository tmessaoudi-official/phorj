//! The spill store: bodies come back whole, nothing has a name on the disk, and a request's bodies go
//! with it.
use super::*;

/// How many bytes this thread's file holds.
fn on_disk() -> u64 {
    STORE.with(|s| {
        let s = s.borrow();
        s.file.as_ref().map_or(0, |f| f.metadata().unwrap().len())
    })
}

#[test]
fn bodies_come_back_whole_in_any_order() {
    reset();
    let a = store(b"first").unwrap();
    let b = store(b"").unwrap();
    let c = store(b"third body").unwrap();
    assert_eq!((b, c), (a + 1, a + 2), "handles count up");
    assert_eq!(read(c).unwrap(), b"third body");
    assert_eq!(read(a).unwrap(), b"first");
    assert_eq!(read(b).unwrap(), b"");
    let d = store(b"after a read").unwrap();
    assert_eq!(read(d).unwrap(), b"after a read");
    assert_eq!(read(c).unwrap(), b"third body");
}

#[test]
fn a_released_body_is_gone_and_its_handle_never_names_another() {
    reset();
    let a = store(b"one request").unwrap();
    assert_eq!(on_disk(), 11);
    release();
    assert_eq!(on_disk(), 0, "the disk space is given back");
    let b = store(b"the next one").unwrap();
    assert!(read(a).unwrap_err().contains("is gone"));
    assert_eq!(read(b).unwrap(), b"the next one");
    assert!(read(-1).is_err() && read(i64::MAX).is_err());
}

/// What the web entry stores is part of the handler, as its captured values are.
#[test]
fn a_body_the_web_entry_made_outlives_every_request() {
    reset();
    let entry = store(b"made at start").unwrap();
    keep();
    release();
    for _ in 0..3 {
        let r = store(b"of a request").unwrap();
        assert_eq!(read(entry).unwrap(), b"made at start");
        release();
        assert!(read(r).is_err());
        assert_eq!(on_disk(), 13);
    }
    reset();
    assert!(read(entry).is_err());
}
