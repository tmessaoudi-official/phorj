//! `Core.FileSystemModule` — the second prelude fragment: the line iterator and the held lock
//! (`FileLock`). Split from `fs_prelude.rs` to keep it under the 300-line soft cap (Invariant 13), the
//! way `Core.Http` is split: the FIRST fragment (`FS_PRELUDE`) carries the imports for both.
pub(crate) const FS_PRELUDE_ITER_LOCK: &str = r#"
// The held lock, as a `Closable` so `using` releases it. Carries an opaque native ticket (an `int`,
// so DEC-348 needs no new `Value`); `close()` is idempotent and declares no `throws`, which is what
// keeps `using (FileLock …)` free of `E-USING-CLOSE-THROWS` boilerplate at every call site.
// DEC-347's line stream (a `ThrowingIterator<string, FileSystemError>` since DEC-774) over an offset. It THROWS from `hasNext`/`next`: a read can fail
// mid-iteration (the file is deleted, permissions change), and the alternative — swallowing it and
// reporting exhaustion — would turn a truncated read into a silently short loop. DEC-257 already
// requires a `foreach` over a throwing iterator to catch or declare, so the cost lands where it should.
class FileLines implements ThrowingIterator<string, FileSystemError> {
  // `buffer`/`index` hold the lines decoded from the current chunk; `exhausted` latches at EOF so a
  // repeated `hasNext()` after the end does not keep re-reading the file.
  // `count` CACHES `List.length(buffer)`. Not a micro-optimisation for its own sake: `List.length` is a
  // native call, and the hot path hit it three times per LINE (twice in `fill`'s loop guard, once in
  // `hasNext`) — measured worth ~2.4x on the 40k-line microbench.
  constructor(
    private string path,
    private mutable int offset,
    private mutable List<string> buffer,
    private mutable int index,
    private mutable int count,
    private mutable bool exhausted
  ) {}
  function hasNext(): bool throws FileSystemError {
    if (this.index < this.count) {
      return true;
    }
    this.fill()?;
    return this.index < this.count;
  }
  function next(): string throws FileSystemError {
    // The common case needs no refill at all — `hasNext` has already run it, and a direct `next()` on a
    // ready buffer must not pay for a check it cannot need.
    if (this.index >= this.count) {
      this.fill()?;
    }
    string line = this.buffer[this.index];
    this.index = this.index + 1;
    return line;
  }
  // The lines read and not handed out yet, all at once: what a `for` over `FileSystem.lines(…)` walks
  // after each `hasNext()`.
  function ready(): List<string> {
    int from = this.index;
    this.index = this.count;
    if (from == 0) { return this.buffer; }
    return List.slice(this.buffer, from, this.count);
  }
  // Refill until a line is available or the file ends. A `while`, not an `if`: a chunk CAN decode to
  // zero lines (a trailing "\n" at the very end of the file yields nothing after the drop below), and
  // treating that as exhaustion would stop the iterator one chunk early.
  private function fill(): void throws FileSystemError {
    while (this.index >= this.count && !this.exhausted) {
      string? read = match (NativeFileSystem.readLinesChunk(this.path, this.offset)) { FileSystemResult.Ok(v) => v, FileSystemResult.Err(e) => FileSystemError.fail(e)? };
      // `if (var …)` binds the NON-null inner, so the chunk needs no `!` unwrap below.
      if (var chunk = read) {
        // Advance by the chunk's BYTE length — the native kept the terminators precisely so this is
        // exact. A character count would desynchronise on the first non-ASCII line.
        this.offset = this.offset + Bytes.length(Bytes.fromString(chunk));
        this.buffer = NativeFileSystem.splitLines(this.buffer, chunk);
        this.count = List.length(this.buffer);
        this.index = 0;
      } else {
        this.exhausted = true;
        this.buffer = new List<string>();
        this.count = 0;
        this.index = 0;
        return;
      }
    }
  }
}

class FileLock implements Closable {
  constructor(private int ticket) {}
  // Both arms discard: releasing must not throw, and the native's release is already idempotent, so
  // there is nothing a caller could do with a failure on this path.
  function close(): void {
    match (NativeFileSystem.lockRelease(this.ticket)) { FileSystemResult.Ok(_) => FileLock.ok(), FileSystemResult.Err(_) => FileLock.ok() };
  }
  private static function ok(): void {}
}
"#;
