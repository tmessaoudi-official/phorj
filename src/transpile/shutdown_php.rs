//! PHP transpiler — the `Runtime.onShutdown` twin (DEC-497, DEC-850), gated by `uses_on_shutdown`.
//!
//! PHP's own `register_shutdown_function` stops at the first callback that throws and turns the exit
//! code into 255. Phorj reports the fault, runs the rest and exits 1, so the handlers sit in one queue
//! that a single registered callback drains.

use super::*;

impl Transpiler {
    /// Whether the program registers a shutdown handler, in which case its exit code is recorded.
    pub(super) fn records_exit_code(program: &Program) -> bool {
        crate::ast::any_expr(
            program,
            &|e| matches!(e, Expr::Member { name, .. } | Expr::Ident(name, _) if name == "onShutdown"),
        )
    }

    /// The PHP argument of an `exit(…)`: recorded when a shutdown handler has to know it.
    pub(super) fn exit_code_php(&mut self, code: String) -> String {
        if !self.records_exit {
            return code;
        }
        self.gates.uses_exit_code = true;
        format!("__phorj_exit_code({code})")
    }

    /// `__phorj_on_shutdown($h)` queues a handler; without an argument (the registered callback) it
    /// runs the queue, including what a handler adds to it. A `Runtime.exit` in a handler is PHP's own
    /// `exit()`: it ends the run there with its code. After a fault, a program that would have exited 0
    /// exits 1; one that already failed keeps its status, which PHP cannot read back for an uncaught
    /// error (`error_get_last` knows) nor for an `exit(n)` (`__phorj_exit_code` recorded it).
    pub(super) fn emit_shutdown_helpers(&mut self) {
        if !self.gates.uses_on_shutdown && !self.gates.uses_exit_code {
            return;
        }
        self.out.push_str(
            r#"function __phorj_exit_code(?int $code = null): int {
    static $last = 0;
    if ($code !== null) { $last = $code; }
    return $last;
}
"#,
        );
        if !self.gates.uses_on_shutdown {
            return;
        }
        self.out.push_str(
            r#"function __phorj_on_shutdown(?callable $h = null) {
    static $queue = [], $registered = false;
    if ($h !== null) {
        $queue[] = $h;
        if (!$registered) { $registered = true; register_shutdown_function(__FUNCTION__); }
        return null;
    }
    $failed = (error_get_last()['type'] ?? 0) === E_ERROR || __phorj_exit_code() !== 0;
    $faulted = false;
    while ($queue !== []) {
        $next = array_shift($queue);
        try { $next(); } catch (\Throwable $e) {
            $faulted = true;
            file_put_contents('php://stderr', "phg: a Runtime.onShutdown handler faulted (" . $e->getMessage() . "); continuing shutdown\n");
        }
    }
    if ($faulted && !$failed) { exit(1); }
    return null;
}
"#,
        );
    }
}
