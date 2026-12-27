//! `Core.FileSystemModule` — the TYPED filesystem PRELUDE source (the phorj-side surface), colocated
//! with the natives it wraps (`fs.rs` / `fs_bodies.rs` / `fs_lock.rs`), the same way the database, mail
//! and http_client prelude sources are colocated with their extensions (DEC-273 wave 3).
//!
//! Moved out of `cli::preludes` by DEC-348.1: that file is a grandfathered Invariant-13 breach, so the
//! size gate FAILS when it grows, and adding `tryWithLock` grew it. Splitting the biggest string const
//! out is the split-as-you-go answer the invariant asks for.
//! `Core.FileSystemModule` (W3, TOP-20 #5 blocker) — the TYPED filesystem prelude: every failure is a catchable
//! `FileSystemError` subtype (contrast the older `Core.File`, whose write/delete failures are uncatchable
//! hard faults — its deprecation is a queued adjudication; this module is purely additive).
//! Listings are SORTED (determinism). Std-only, always compiled (no feature gate). The taxonomy is
//! FileSystem-PREFIXED throughout (`FileSystemNotFoundError`, not `NotFound` — a bare generic name would CAPTURE
//! user-space classes via the injected-type discipline; caught live when the then-flat
//! `examples/web/server.phg` — now the `examples/web/server/` project — had its own `NotFound` class
//! collide).
pub(crate) const FS_PRELUDE: &str = r#"
import Core.Native.FileSystem as NativeFileSystem;
import Core.String;
import Core.List;
import Core.ClosableModule;
import Core.IteratorModule;
import Core.Bytes;
import Core.Option;

// Prelude-local result carrier (NOT Core.Result — the Core.Database injection-order rationale).
enum FileSystemResult<T> { Ok(T value), Err(string message) }

open class FileSystemError implements Error {
  // What the operating system said, when it is the system that refused: a detail for a log, whose words can
  // differ between systems. `message` is Phorj's own and the same everywhere (DEC-842).
  public private(set) mutable string? systemMessage = null;
  constructor(public string message) {}
  // `<<Kind>>message`, or `<<Kind:what the system said>>message`.
  static function fail(string message): never throws FileSystemError {
    List<string> parts = String.splitOnce(message, ">>");
    if (String.startsWith(message, "<<") && List.length(parts) > 1) {
      List<string> marker = String.splitOnce(String.removePrefix(parts[0], "<<"), ":");
      string text = parts[1];
      mutable FileSystemError? known = null;
      if (marker[0] == "NotFound") { known = new FileSystemNotFoundError(text); }
      if (marker[0] == "PermissionDenied") { known = new FileSystemPermissionDeniedError(text); }
      if (marker[0] == "AlreadyExists") { known = new FileSystemAlreadyExistsError(text); }
      if (marker[0] == "NotADirectory") { known = new FileSystemNotADirectoryError(text); }
      if (marker[0] == "IsADirectory") { known = new FileSystemIsADirectoryError(text); }
      if (marker[0] == "DirNotEmpty") { known = new FileSystemDirNotEmptyError(text); }
      if (marker[0] == "FileSystemIoError") { known = new FileSystemIoError(text); }
      if (marker[0] == "NoSpace") { known = new FileSystemNoSpaceError(text); }
      if (marker[0] == "NotSynced") { known = new FileSystemNotSyncedError(text); }
      if (var e = known) {
        if (List.length(marker) > 1) { e.systemMessage = marker[1]; }
        throw e;
      }
    }
    throw new FileSystemError(message);
  }
}

class FileSystemNotFoundError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
class FileSystemPermissionDeniedError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
class FileSystemAlreadyExistsError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
class FileSystemNotADirectoryError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
class FileSystemIsADirectoryError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
class FileSystemDirNotEmptyError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
open class FileSystemIoError extends FileSystemError { constructor(string message) { parent.constructor(message); } }
// DEC-742: the disk (or quota) is full. Still a FileSystemIoError, so code catching that keeps working.
class FileSystemNoSpaceError extends FileSystemIoError { constructor(string message) { parent.constructor(message); } }
// DEC-712: the file WAS replaced (or created), only its folder fsync failed, so it may not survive a
// crash. Distinct from every other failure of a durable verb, which changes nothing.
class FileSystemNotSyncedError extends FileSystemError { constructor(string message) { parent.constructor(message); } }

// DEC-652 — what `lstat` says about a path itself (a link is not followed): `isFile` is false for a
// link, `size` is the link's own length, `mode` the permission bits (Windows: 0o444 read-only, else 0o666).
class LinkInfo {
  constructor(public bool isLink, public bool isFile, public int size, public int mode) {}
}

// The typed filesystem surface (static module functions — filesystem state is ambient, so an
// instance would carry nothing; the SORTED listings + typed errors are the value).
class FileSystem {
  static function readText(string path): string throws FileSystemError {
    return match (NativeFileSystem.readText(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function readBytes(string path): bytes throws FileSystemError {
    return match (NativeFileSystem.readBytes(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function writeText(string path, string contents): void throws FileSystemError {
    match (NativeFileSystem.writeText(path, contents)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function writeBytes(string path, bytes contents): void throws FileSystemError {
    match (NativeFileSystem.writeBytes(path, contents)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function appendText(string path, string contents): void throws FileSystemError {
    match (NativeFileSystem.appendText(path, contents)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function copy(string from, string to): void throws FileSystemError {
    match (NativeFileSystem.copy(from, to)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function move(string from, string to): void throws FileSystemError {
    match (NativeFileSystem.move(from, to)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function delete(string path): void throws FileSystemError {
    match (NativeFileSystem.delete(path)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function size(string path): int throws FileSystemError {
    return match (NativeFileSystem.size(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function exists(string path): bool throws FileSystemError {
    return match (NativeFileSystem.exists(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function isFile(string path): bool throws FileSystemError {
    return match (NativeFileSystem.isFile(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function isDir(string path): bool throws FileSystemError {
    return match (NativeFileSystem.isDir(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // Recursive create (mkdir -p semantics); removeDir removes ONE EMPTY dir; removeDirAll is the
  // loud recursive delete (refuses "/", "." and "..").
  // DEC-763: `mode` (as `0o700`) is the permission bits of every folder this creates, exactly and from the
  // start, whatever the umask. A folder already there is refused when it is open wider than `mode`.
  // Windows has only the read-only flag: `mode` at creation changes nothing there.
  static function createDir(string path, int? mode = null): void throws FileSystemError {
    if (var bits = mode) {
      match (NativeFileSystem.createDirMode(path, bits)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
      return;
    }
    match (NativeFileSystem.createDir(path)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function removeDir(string path): void throws FileSystemError {
    match (NativeFileSystem.removeDir(path)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function removeDirAll(string path): void throws FileSystemError {
    match (NativeFileSystem.removeDirAll(path)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // Entry NAMES of one directory, sorted; walk = every FILE under a root as sorted relative paths.
  static function listDir(string path): List<string> throws FileSystemError {
    return match (NativeFileSystem.listDir(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function walk(string root): List<string> throws FileSystemError {
    return match (NativeFileSystem.walk(root)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function tempDir(): string throws FileSystemError {
    return match (NativeFileSystem.tempDir()) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // DEC-347 — STREAMING line reads. `lines(path)` is a `ThrowingIterator<string, FileSystemError>`, so it is foreach-able and
  // reads O(chunk) memory rather than slurping the file: `readText` on an 88 MB file costs ~200 MB,
  // which is the gap this closes.
  //
  // No file HANDLE exists — the ruling rejected a `FileHandle` type (blocked by C4: no transpiling
  // precedent for an opaque handle). The iterator's whole state is a byte OFFSET in an `int`, so there
  // is nothing to leak and nothing to close, and swapping in a real handle later stays non-breaking
  // because the user-facing syntax never mentions the mechanism.
  //
  // Line terminators are STRIPPED from what the iterator yields (`\n`, and a preceding `\r` so CRLF
  // files read the same as LF ones) — the terminator is a delimiter, not data.
  static function lines(string path): ThrowingIterator<string, FileSystemError> {
    return new FileLines(path, 0, new List<string>(), 0, 0, false);
  }
  // DEC-422(a) — the FAST path for the common case: read every line, do something with each.
  //
  // Same lines as `lines(path)`, same terminator rules, but the loop runs INSIDE the native (and
  // inside `fgets` on the PHP leg), so there are no per-line phorj virtual calls. A `for`
  // directly over `lines(…)` reads a chunk at a time and pays no call per line either
  // (`checker::rewrite_foreach::lines`); the iterator held in a variable pays a `hasNext` plus a `next`.
  //
  // What you give up for it: the body is a CLOSURE, so there is no `break`, no `return` from the
  // enclosing function, and the only error it may throw is `FileSystemError` (a native parameter type
  // is fixed in Rust; the same restriction `withLock` carries). Reach for `lines` when you need any of
  // those, or when you need a `ThrowingIterator` as a VALUE to pass along.
  static function forEachLine(string path, (string) => void throws FileSystemError fn): void throws FileSystemError {
    match (NativeFileSystem.forEachLine(path, fn)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // DEC-348 — scoped advisory file locking. `withLock` is a THIN wrapper over `using` (DEC-364):
  // that is the whole design, and it is why DEC-348 was sequenced after it. The release is
  // guaranteed by construction — there is no leak path, because there is no way to hold the lock
  // without the `using` block that releases it, on every exit edge including a throw.
  //
  // Whole-file and ADVISORY: it excludes other flock/`FileSystem.withLock` users, NOT arbitrary
  // readers/writers. Byte-range locking and timeouts were both REJECTED by the ruling (byte-range
  // needs `fcntl`; a timeout would need a spin-sleep bandaid).
  //
  // Under `spawn`, a task that waits for the lock lets the others run. A lock the program already holds
  // and cannot release while it waits (nested on one file, say) is a `FileSystemError` (DEC-841).
  //
  // The lock file is created if absent and never truncated — locking must not destroy the content
  // the lock protects.
  //
  // [Unverified on Windows] Windows is a shipped target, its lock semantics may be MANDATORY rather
  // than advisory, and Windows CI (`fs-windows`, DEC-710) runs no second holder. Verified on Linux only: `/proc/locks` shows
  // `FLOCK ADVISORY`, and a Rust holder and a PHP `flock()` holder block each other both ways.
  static function withLock<T>(string path, () => T throws FileSystemError fn): T throws FileSystemError {
    using (FileLock guard = FileSystem.acquireLock(path)?) {
      return fn()?;
    }
  }
  // DEC-348 — the NON-BLOCKING sibling. Returns `Option<T>`, ruled by the developer 2026-07-31 over
  // the cheaper `T?`: with `T?`, a busy lock and a closure that legitimately returned null are the
  // SAME value, so the ambiguity is invisible at the call site and type-checks clean. `None` here
  // means only *the lock was busy*; `Some(v)` means the closure ran and returned `v`, `v` possibly
  // null itself. That distinction is the whole reason this returns `Option`.
  //
  // Same release guarantee as `withLock`: the hold is a `using` block, so the only difference between
  // the two is whether a busy lock blocks or reports.
  static function tryWithLock<T>(string path, () => T throws FileSystemError fn): Option<T> throws FileSystemError {
    // `0` is the native's NOT_ACQUIRED sentinel (tickets are 1-based precisely so it can be) — NOT an
    // error: contention is the expected outcome this function exists to report. A real I/O failure
    // still arrives as `Err` and still throws.
    int ticket = match (NativeFileSystem.lockTryAcquire(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
    if (ticket == 0) {
      return new Option.None();
    }
    using (FileLock guard = new FileLock(ticket)) {
      return new Option.Some(fn()?);
    }
  }
  // R3 (DEC-652, DEC-711..718) — DURABLE writes. Each one changes the file whole or not at all, and
  // none creates a missing folder (DEC-716: `createDir` first). A `FileSystemNotSyncedError` means the
  // change IS in place but its folder fsync failed (DEC-712). writeAtomic keeps the replaced file's
  // mode (DEC-715); createNew never overwrites (any existing entry, a dangling link included, is
  // AlreadyExists) and is never partial (DEC-711); appendDurable fsyncs or cuts the file back to its
  // old size, and never creates the file (DEC-714).
  static function writeAtomic(string path, string contents): void throws FileSystemError {
    match (NativeFileSystem.writeAtomic(path, contents)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // `mode` (DEC-763): the new file has exactly these permission bits before its first byte is written.
  static function createNew(string path, string contents, int? mode = null): void throws FileSystemError {
    match (NativeFileSystem.createNew(path, contents, mode)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function createNewBytes(string path, bytes contents, int? mode = null): void throws FileSystemError {
    match (NativeFileSystem.createNewBytes(path, contents, mode)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function appendDurable(string path, string contents): void throws FileSystemError {
    match (NativeFileSystem.appendDurable(path, contents)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // R3b (DEC-720): durable copies that keep the SOURCE's mode, set on the temp before its first byte, so a
  // private file never has a readable copy. copyAtomic replaces the target whole (its own mode is not
  // kept); copyNew never overwrites (an existing entry, a dangling link included, is AlreadyExists).
  static function copyAtomic(string from, string to): void throws FileSystemError {
    match (NativeFileSystem.copyAtomic(from, to)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function copyNew(string from, string to): void throws FileSystemError {
    match (NativeFileSystem.copyNew(from, to)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // DEC-763: set the permission bits of what is at `path` (a link is followed); `linkInfo(path).mode`
  // reads them. On Windows only the read-only flag can change: it is set when `mode` has no owner write
  // bit (`0o200`), as PHP's `chmod` does there.
  static function setMode(string path, int mode): void throws FileSystemError {
    match (NativeFileSystem.setMode(path, mode)) { FileSystemResult.Ok(_) => FileSystem.ok(), FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // G11c (DEC-744): the absolute path with every link and `.`/`..` resolved against the disk; the file
  // must exist (a missing one, or a dangling link, is FileSystemNotFoundError; a link loop a plain
  // FileSystemIoError). `Path.normalize` folds by text alone and never reads the disk.
  static function realPath(string path): string throws FileSystemError {
    return match (NativeFileSystem.realPath(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  static function linkInfo(string path): LinkInfo throws FileSystemError {
    List<int> f = match (NativeFileSystem.linkInfo(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
    return new LinkInfo(f[0] == 1, f[1] == 1, f[2], f[3]);
  }
  // A non-blocking exclusive lock held until the process exits (DEC-652): `true` when this process
  // holds it (a repeat call too), `false` when another process does. `withLock`/`tryWithLock` on the
  // same path then throw rather than wait on the process's own lock (DEC-713). One lock per OS
  // process on every leg: `phg serve` workers are threads of one process (all `true`); php-fpm
  // workers are separate processes, so a second fpm worker gets `false` (DEC-718).
  static function lockForProcess(string path): bool throws FileSystemError {
    return match (NativeFileSystem.lockForProcess(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
  }
  // Internal — the `using` subject. Not the user-facing surface: reaching for this instead of
  // `withLock` would reintroduce exactly the leak path the ruling rejected in option (B).
  private static function acquireLock(string path): FileLock throws FileSystemError {
    int ticket = match (NativeFileSystem.lockAcquire(path)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
    return new FileLock(ticket);
  }
  private static function ok(): void {}
}
"#;
