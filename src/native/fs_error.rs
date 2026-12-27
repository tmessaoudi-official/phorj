//! `Core.FileSystemModule` — how a failure becomes the text `FileSystemError.fail` reads (DEC-842).
//!
//! `<<Kind>>message` for a reason in Phorj's own words, `<<Kind:what the system said>>message` for one of the
//! system. The message is the same on every leg; the system's words, which may differ between systems, are
//! the error's `systemMessage`. The PHP twin is `src/transpile/fs_error_php.rs`.

/// Why a file cannot be read as text.
pub(super) const NOT_UTF8: &str = "not UTF-8, use readBytes";

/// A failure in Phorj's own words, the same on every leg.
pub(super) fn marker(kind: &str, op: &str, path: &str, detail: &str) -> String {
    format!("<<{kind}>>Core.FileSystemModule.{op}: `{path}`: {detail}")
}

/// Classify a std::io error into the `FileSystemError` taxonomy marker. The system's text goes into the
/// marker, for `systemMessage`: the message holds only what every leg says (DEC-842).
pub(super) fn classify(op: &str, path: &str, e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    let kind = match e.kind() {
        K::NotFound => "NotFound",
        K::PermissionDenied => "PermissionDenied",
        K::AlreadyExists => "AlreadyExists",
        K::NotADirectory => "NotADirectory",
        K::IsADirectory => "IsADirectory",
        K::DirectoryNotEmpty => "DirNotEmpty",
        // DEC-742: a full disk (ENOSPC, Windows ERROR_DISK_FULL) is its own subclass of FileSystemIoError.
        K::StorageFull => "NoSpace",
        _ => "FileSystemIoError",
    };
    if e.kind() == K::InvalidInput && e.raw_os_error().is_none() {
        return marker(kind, op, path, "a path holds a NUL byte");
    }
    let text = system_text(kind, e);
    format!("<<{kind}:{text}>>Core.FileSystemModule.{op}: `{path}`")
}

/// What the system says of `e`, without the number Rust adds.
#[cfg(unix)]
pub(super) fn system_text(_kind: &str, e: &std::io::Error) -> String {
    let text = e.to_string();
    match text.rfind(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// Windows words its errors in the user's language; PHP gives the POSIX words there, and so does this.
#[cfg(not(unix))]
pub(super) fn system_text(kind: &str, e: &std::io::Error) -> String {
    match kind {
        "NotFound" => "No such file or directory".into(),
        "PermissionDenied" => "Permission denied".into(),
        "AlreadyExists" => "File exists".into(),
        "NotADirectory" => "Not a directory".into(),
        "IsADirectory" => "Is a directory".into(),
        "DirNotEmpty" => "Directory not empty".into(),
        "NoSpace" => "No space left on device".into(),
        _ => e.to_string().replace('>', ""),
    }
}
