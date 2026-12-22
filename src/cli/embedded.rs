//! The start-up of a binary built by `phg build`: it carries its program, and runs or serves it
//! according to what its container bakes in (DEC-653 (a)). Moved out of `main.rs` (a grandfathered
//! size-gate breach, Invariant 13).
//!
//! A binary built since DEC-746 (1a) carries a project archive: it installs the archive as the
//! loader's only source (`loader::vfs`) and then runs exactly what `phg run <entry>` /
//! `phg serve <entry>` run. One built before carries a single source, run as a loose file.

use std::path::Path;

use crate::ast::EntryRole;
use crate::bundle::{Embedded, EmbeddedProgram};
use crate::profile::Profile;

use super::RunFailure;

/// Run or serve the embedded program, then exit. Never returns.
pub fn run_embedded(embedded: Embedded) -> ! {
    let Embedded { program, baked } = embedded;
    // M-DX S0: a shipped artifact runs at the profile baked into its container (Release by
    // default) — no env var flips the PROFILE (PHG_NO_JIT flips only the engine).
    crate::profile::set_active(baked.profile);
    // A standalone built binary runs as a normal executable, so `Core.Process.arguments()` reads the
    // real process arguments (everything after the program name). A served binary too: its argv is
    // the program's, never `phg serve` flags (DEC-653 (a)).
    crate::native::set_process_args(super::program_args_or_exit());
    // DEC-273: artifacts JIT by default (measured ~110× on hot pure loops); `PHG_NO_JIT=1`
    // is the byte-identical pure-VM escape hatch (env — the argv belongs to the program).
    #[cfg(feature = "jit")]
    if std::env::var("PHG_NO_JIT").is_ok_and(|v| !v.is_empty() && v != "0") {
        crate::vm::set_jit_enabled(false);
    }
    match program {
        EmbeddedProgram::Source(source) => match baked.role {
            EntryRole::Cli => {
                crate::live_out::enable(); // DEC-673: a Cli binary streams its stdout live
                finish(super::cmd_run_exit(&source))
            }
            EntryRole::Web => serve(&source, baked.profile),
        },
        EmbeddedProgram::Archive(archive) => {
            let entry = crate::loader::vfs::install_replay(archive);
            match baked.role {
                EntryRole::Cli => {
                    crate::live_out::enable();
                    run_project(&entry)
                }
                EntryRole::Web => serve_project(&entry, baked.profile),
            }
        }
    }
}

/// The Cli role of a project binary: what `phg run <entry>` runs, loaded from the archive.
fn run_project(entry: &Path) -> ! {
    finish(super::pipeline::on_deep_stack(|| {
        let unit = crate::loader::load(entry).map_err(|message| RunFailure {
            stdout: String::new(),
            message,
            exit: None,
        })?;
        super::run_program_exit(&unit)
    }))
}

/// Batch-1 B: a built binary honors `main`'s `int` return as its process exit status.
fn finish(outcome: Result<(String, i64), RunFailure>) -> ! {
    match outcome {
        Ok((text, code)) => {
            super::write_stdout(&text);
            std::process::exit(i32::try_from(code).unwrap_or(1));
        }
        Err(err) => {
            super::write_stdout(&err.stdout); // DEC-530: the output written before the fault, first
            eprintln!("{err}");
            std::process::exit(err.status());
        }
    }
}

/// The Web role: what a bare `phg serve <file>` does — the address, timeout and workers come from the
/// program's `ServeConfig` or the serve defaults, the profile from the container.
fn serve(source: &str, profile: Profile) -> ! {
    let profile = super::serve_preamble(profile == Profile::Dev);
    let res = super::pipeline::on_deep_stack(|| super::pipeline::parse_program(source)).and_then(
        |prog| {
            super::serve_program(
                &prog,
                source,
                &crate::serve::ServeFlags::default(),
                profile,
                false,
            )
        },
    );
    served(res)
}

/// The Web role of a project binary: what `phg serve <entry>` serves, loaded from the archive.
fn serve_project(entry: &Path, profile: Profile) -> ! {
    let profile = super::serve_preamble(profile == Profile::Dev);
    let res = crate::loader::load(entry).and_then(|unit| {
        super::serve_program(
            &unit.program,
            &unit.diag_src,
            &crate::serve::ServeFlags::default(),
            profile,
            false,
        )
    });
    served(res)
}

fn served<T>(res: Result<T, String>) -> ! {
    match res {
        Ok(_) => std::process::exit(0),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}
