//! DEC-653 (a), plan row R5: what a binary built by `phg build` runs is chosen at BUILD time.
//!
//! A program whose only entry is `#[Entry(kind: EntryKind.Web)]` builds a binary that serves; a
//! Cli-only one builds a binary that runs; a program with both says which with `--role web|cli`. The
//! choice is baked into the artifact's container (`bundle::container::Baked`), never read from the
//! artifact's argv, which belongs to the program.
//!
//! Also the `phg build` dispatch, moved out of `main.rs` (a grandfathered size-gate breach,
//! Invariant 13) so the program is loaded, checked and given its role ONCE for the host, `--target`
//! and `--all` paths alike. The build loads the entry as `phg run` does and packs every file the
//! program is made of (DEC-746 (1a), `loader::vfs`), so the binary runs what `phg run` runs.

use crate::ast::{entry_for, EntryRole, Program};
use crate::bundle::container::{encode_container_kind, Baked, KIND_ARCHIVE};

/// A program with both a Cli and a Web entry, built with no `--role`.
pub const E_BUILD_ROLE_AMBIGUOUS: &str = "E-BUILD-ROLE-AMBIGUOUS";
/// `--role` names an entry kind the program does not declare.
pub const E_BUILD_ROLE_ABSENT: &str = "E-BUILD-ROLE-ABSENT";
/// A program that declares no entry at all, built with no `--role` (DEC-746 (2a)).
pub const E_BUILD_NO_ENTRY: &str = "E-BUILD-NO-ENTRY";

/// The role the artifact is built for, or the rendered refusal.
///
/// A program with NEITHER entry is refused (DEC-746 (2a)): its binary would have nothing to start and
/// would fail the moment it ran.
pub fn decide(program: &Program, flag: Option<EntryRole>) -> Result<EntryRole, String> {
    let has = |r| entry_for(program, r).is_some();
    match flag {
        Some(role) if has(role) => Ok(role),
        Some(role) => Err(absent(role, has(other(role)))),
        None => match (has(EntryRole::Cli), has(EntryRole::Web)) {
            (true, true) => Err(format!(
                "{E_BUILD_ROLE_AMBIGUOUS}: this program declares both an `#[Entry(kind: \
                 EntryKind.Cli)]` entry and an `#[Entry(kind: EntryKind.Web)]` one, so its binary \
                 cannot tell whether to run or to serve. Build with `--role cli` (the binary runs the \
                 command-line entry) or `--role web` (the binary serves). (`phg explain \
                 {E_BUILD_ROLE_AMBIGUOUS}`)"
            )),
            (false, true) => Ok(EntryRole::Web),
            (true, false) => Ok(EntryRole::Cli),
            (false, false) => Err(format!(
                "{E_BUILD_NO_ENTRY}: this program declares no entry, so a binary built from it would \
                 have nothing to run. Mark the function the binary should start with \
                 `#[Entry(kind: EntryKind.Cli)]` (the binary runs it) or `#[Entry(kind: \
                 EntryKind.Web)]` (the binary serves); a function named `main` is not an entry by its \
                 name. (`phg explain {E_BUILD_NO_ENTRY}`)"
            )),
        },
    }
}

const fn other(role: EntryRole) -> EntryRole {
    match role {
        EntryRole::Cli => EntryRole::Web,
        EntryRole::Web => EntryRole::Cli,
    }
}

/// `(the --role value, its kind, what its binary does)`.
const fn facts(role: EntryRole) -> (&'static str, &'static str, &'static str) {
    match role {
        EntryRole::Cli => ("cli", "EntryKind.Cli", "runs"),
        EntryRole::Web => ("web", "EntryKind.Web", "serves"),
    }
}

fn absent(role: EntryRole, other_declared: bool) -> String {
    let (flag, kind, does) = facts(role);
    let (other_flag, other_kind, _) = facts(other(role));
    let fix = if other_declared {
        format!(
            "It declares an `#[Entry(kind: {other_kind})]` one: build without `--role`, or with \
             `--role {other_flag}`."
        )
    } else {
        format!("Add an `#[Entry(kind: {kind})]` function, or drop `--role`.")
    };
    format!(
        "{E_BUILD_ROLE_ABSENT}: `--role {flag}` builds a binary that {does} the program's \
         `#[Entry(kind: {kind})]` entry, but this program declares none. {fix} (`phg explain \
         {E_BUILD_ROLE_ABSENT}`)"
    )
}

/// Load `file` as `phg run` does while recording what the loader reads, decide the role, check the
/// program as `phg check` does, and return the packed archive and the role. All of it on the deep
/// stack: a nesting the build handles must not abort on the 8 MB main thread first.
fn pack(file: &str, flag: Option<EntryRole>) -> Result<(Vec<u8>, EntryRole), String> {
    let entry = std::path::Path::new(file)
        .canonicalize()
        .map_err(|e| format!("cannot read {}: {e}", crate::diagnostic::one_line(file)))?;
    super::pipeline::on_deep_stack(|| {
        let (unit, archive) = crate::loader::vfs::load_recorded(&entry)?;
        let role = decide(&unit.program, flag)?;
        super::pipeline::check_program(&unit.program, &unit.diag_src)?;
        Ok((archive.encode(), role))
    })
}

/// `phg build <file> [flags]` (not `--php`, which `main.rs` handles first): parse the flags, pack the
/// program, build, print the report. Never returns.
pub fn build_main(file: &str, flags: &[String], usage_exit: fn() -> !) -> ! {
    let f = match super::build_flags::parse(flags) {
        Ok(f) => f,
        Err(super::build_flags::FlagError::Usage) => usage_exit(),
        Err(super::build_flags::FlagError::SigningIsPhase3) => {
            eprintln!("signing is Phase 3");
            std::process::exit(2);
        }
    };
    let res = pack(file, f.role).and_then(|(archive, role)| {
        let baked = Baked {
            profile: f.profile,
            role,
        };
        let container = encode_container_kind(KIND_ARCHIVE, &archive, baked);
        if f.all {
            crate::bundle::cross::build_all(file, &container, f.out.as_deref())
        } else if let Some(t) = &f.target {
            crate::bundle::cross::build_target(file, &container, t, f.out.as_deref())
        } else {
            super::cmd_build(file, &container, f.out.as_deref())
        }
    });
    match res {
        Ok(text) => {
            super::write_stdout(&text);
            std::process::exit(0);
        }
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

/// `phg explain` for the three codes above (the `text(code) -> Option<&'static str>` contract of the
/// sub-catalogs).
pub(super) fn explain(code: &str) -> Option<&'static str> {
    Some(match code {
        "E-BUILD-ROLE-AMBIGUOUS" => {
            "E-BUILD-ROLE-AMBIGUOUS \u{2014} `phg build` cannot tell what the binary should do.\n\n\
             A built binary does ONE thing when it starts: it runs the program's\n\
             `#[Entry(kind: EntryKind.Cli)]` entry, or it serves its `#[Entry(kind: EntryKind.Web)]`\n\
             one. A program that declares only one of them builds a binary that does that one. A\n\
             program that declares both says which at build time:\n\n\
                 phg build app.phg --role web   # ./app serves, with the program's ServeConfig\n\
                 phg build app.phg --role cli   # ./app runs the command-line entry\n\n\
             The choice is baked into the binary. Its command line belongs to the program\n\
             (`Process.arguments()`), so it cannot switch roles or take `phg serve` flags at run time.\n"
        }
        "E-BUILD-ROLE-ABSENT" => {
            "E-BUILD-ROLE-ABSENT \u{2014} `--role` names an entry the program does not declare.\n\n\
             `phg build --role web` builds a binary that serves the program's\n\
             `#[Entry(kind: EntryKind.Web)]` entry, and `--role cli` one that runs its\n\
             `#[Entry(kind: EntryKind.Cli)]` entry. A program without that entry has nothing for the\n\
             binary to start, so the build is refused rather than producing a binary that fails\n\
             when it starts. Add the entry, or build without `--role`: a program with one entry\n\
             builds for that one.\n"
        }
        "E-BUILD-NO-ENTRY" => {
            "E-BUILD-NO-ENTRY \u{2014} `phg build` was given a program that declares no entry.\n\n\
             A built binary starts the program's `#[Entry(kind: EntryKind.Cli)]` function (it runs)\n\
             or its `#[Entry(kind: EntryKind.Web)]` one (it serves). A program with neither has\n\
             nothing to start, so the build is refused rather than writing a binary that fails the\n\
             moment it runs. The attribute is what makes an entry: a function named `main` is not\n\
             one by its name.\n\n\
                 #[Entry(kind: EntryKind.Cli)]\n\
                 function main(): void { ... }\n\n\
             A library file has no entry by design: check it with `phg check`, or build the program\n\
             that imports it.\n"
        }
        _ => return None,
    })
}
