//! `Core.Process`'s injected classes (DEC-472, DEC-758), injected when a program imports `Core.Process`.
//!
//! `run`, `which`, `arguments` and `workingDirectory` are natives of the module; `runWith` is a static
//! method of the injected class `Process`, because it throws and a native cannot declare `throws`. Both
//! are written `Process.<name>(…)`: a native of the module is looked up first, then the class.
//!
//! `ProcessResult` is what `run`/`runWith` return; `ProcessOptions` carries the knobs that cannot
//! ride on a fixed-arity native (developer-ruled 2026-09-04: `run(program, args)` for the common
//! case, `runWith(program, args, options)` when you need more). The options class is a promoted
//! constructor with defaults, the `Http.ServeConfig` shape, so named arguments select what you set:
//! `new Process.ProcessOptions(timeout: 30, cwd: "/tmp")`.
//!
//! `ProcessOutcome` is internal, the carrier `Core.Native.Process.runWith` answers with (`kind`: 0 = the
//! child ended, 1 = it could not be started, 2 = the time limit, 3 = the output limit).
pub(crate) const PROCESS_PRELUDE: &str = r#"
import Core.Map;
import Core.List;
import Core.Native.Process as NativeProcess;
class ProcessResult {
  constructor(public string stdout, public string stderr, public int exitCode) {}
  // The overwhelmingly common question, so it gets a name rather than a magic comparison.
  function succeeded() -> bool { return this.exitCode == 0; }
}
class ProcessOptions {
  constructor(
    // Seconds; 0 = wait indefinitely. A process still running at the deadline is KILLED and
    // `runWith` throws a ProcessTimeoutError.
    public int timeout = 0,
    public string? cwd = null,
    // Added to the inherited environment; a null value is not expressible, so use an empty string.
    public Map<string, string>? env = null,
    // Bytes per captured stream; 0 = no bound. A child that writes more is KILLED and `runWith`
    // throws a ProcessOutputLimitError (64 MiB, the native side's DEFAULT_MAX_OUTPUT).
    public int maxOutput = 67108864,
    // What the child reads on its standard input, then end-of-file; null = an empty input.
    public bytes? stdin = null
  ) {}
}
// What `Process.runWith` throws: this class itself when the program cannot be started, a subclass when
// the child was killed. `stdout` and `stderr` hold what was captured before the kill.
open class ProcessError implements Error {
  constructor(public string message, public string stdout = "", public string stderr = "") {}
}
class ProcessTimeoutError extends ProcessError {
  constructor(string message, string stdout = "", string stderr = "") { parent.constructor(message, stdout, stderr); }
}
class ProcessOutputLimitError extends ProcessError {
  constructor(string message, string stdout = "", string stderr = "") { parent.constructor(message, stdout, stderr); }
}
class ProcessOutcome {
  constructor(public int kind, public string message, public string stdout, public string stderr, public int exitCode) {}
}
class Process {
  static function runWith(string program, List<string> args, ProcessOptions options): ProcessResult throws ProcessError {
    ProcessOutcome o = NativeProcess.runWith(program, args, options);
    if (o.kind == 2) { throw new ProcessTimeoutError(o.message, o.stdout, o.stderr); }
    if (o.kind == 3) { throw new ProcessOutputLimitError(o.message, o.stdout, o.stderr); }
    if (o.kind != 0) { throw new ProcessError(o.message, o.stdout, o.stderr); }
    return new ProcessResult(o.stdout, o.stderr, o.exitCode);
  }
}
"#;
