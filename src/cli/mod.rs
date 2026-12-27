//! CLI pipeline helpers, kept in the library so they are unit-testable without
//! spawning the binary. `main.rs` is a thin dispatcher over these. Each command
//! is `fn(&str) -> Result<String, String>`: `Ok` is text to print verbatim
//! (newline-terminated where appropriate), `Err` is a rendered error message.

use crate::ast::Program;
use crate::chunk::{BytecodeProgram, Chunk, Op};
use crate::compiler::compile_with;
use crate::interpreter::interpret;
use crate::parser::Parser;
use crate::tokenizer::lex;
use crate::vm::Vm;

// Self-contained command groups (M-Decomp W1.2): the `explain` diagnostic-code table and the
// `bench` profiling suite. Re-exported so callers keep referring to `cli::cmd_explain` etc.
mod argv;
mod benchmark;
pub mod build_flags;
mod build_php;
mod build_role;
mod debug_repl;
mod embedded;
mod explain;
mod explain_config;
mod explain_invoke;
mod format_cmd;
pub(crate) mod http_header_prelude;
pub(crate) mod http_prelude;
pub(crate) mod http_request_prelude;
pub(crate) mod http_serve_prelude;
pub mod pm;
mod rewrite_new;
pub(crate) mod serve_config_prelude;
mod test_runner;
pub use argv::{args_or_exit, program_args_or_exit};
pub use benchmark::{
    cmd_benchmark, cmd_benchmark_json, cmd_benchmark_vs_php, cmd_benchmark_vs_php_json,
};
pub use build_php::cmd_build_php;
pub use debug_repl::run_repl;
/// See [`crate::diagnostic::one_line`].
pub fn one_line(text: &str) -> String {
    crate::diagnostic::one_line(text)
}
pub use explain::{cmd_explain, explain_text};
pub use format_cmd::{cmd_format, format_source};
pub use rewrite_new::cmd_rewrite_new;
pub use test_runner::cmd_test;

mod help;
mod injected_clash;
mod json_codec;
mod ladder;
pub(crate) mod module_catalog;
mod pipeline;
mod prelude_lookup;
mod prelude_spans;
pub mod role_mismatch;
mod run_exit;
mod serve_cli;
mod serve_pipeline;
mod stdout;
pub(crate) use prelude_lookup::{is_library_module, is_library_variant};
pub(crate) use prelude_spans::INJECTED_SPAN_BASE;
pub(crate) mod preludes;

pub use self::build_role::{
    build_main, decide as build_role, E_BUILD_ROLE_ABSENT, E_BUILD_ROLE_AMBIGUOUS,
};
pub use self::embedded::run_embedded;
pub use self::help::*;
pub use self::pipeline::*;
pub(crate) use self::preludes::*;
pub use self::role_mismatch::E_NO_ENTRY_FOR_ROLE;
pub use self::run_exit::{
    cmd_run_exit, cmd_treewalk_exit, run_program_exit, treewalk_program_exit, RunFailure,
};
pub use self::serve_cli::serve_main;
pub use self::serve_pipeline::{serve_preamble, serve_program, serve_with_defaults};
pub use self::stdout::{write_stdout, EXIT_STDOUT_CLOSED};
// Public seam for the test harnesses: which feature-gated Core modules are absent in this build
// (differential/example sweeps skip their examples loudly instead of failing E-EXTENSION-DISABLED).
pub use self::preludes::unavailable_gated_modules;

#[cfg(test)]
mod tests;
