//! Self-contained-executable support (M2.5). Embed a `.phg` program as a named section in a phorj
//! binary and detect+extract it at startup. std-only: the readers are hand-rolled (no `object`/
//! `goblin`) because they link into the produced binary. `unsafe` is forbidden crate-wide (lib.rs).
pub mod archive;
pub mod container;
pub mod cross;
mod elf;
mod macho;
pub mod manifest;
mod pe;
pub mod section;
pub mod sha256;
pub(crate) mod stub_cache;

pub use container::encode_container;
pub use section::{find_section, ELF_PE_SECTION as SECTION_NAME};

/// An embedded program and what it was built to do.
pub struct Embedded {
    pub program: EmbeddedProgram,
    pub baked: container::Baked,
}

/// What a built binary carries: one source (an artifact built before DEC-746 (1a)), or the project
/// archive the loader replays.
pub enum EmbeddedProgram {
    Source(String),
    Archive(archive::Archive),
}

/// If this executable carries an embedded phorj payload, return its source **and what its container
/// bakes in** — the build profile (M-DX S0) and the role (DEC-653). Any failure — no payload, unreadable
/// `current_exe`, malformed image, bad CRC — returns `None`, so the caller falls through to normal CLI
/// dispatch. Never panics.
pub fn embedded_program() -> Option<Embedded> {
    let exe = std::env::current_exe().ok()?;
    let bytes = std::fs::read(exe).ok()?;
    let section = section::find_section(&bytes)?;
    let (kind, payload, baked) = container::decode_container_kind(section)?;
    let program = if kind == container::KIND_ARCHIVE {
        EmbeddedProgram::Archive(archive::Archive::decode(&payload)?)
    } else {
        EmbeddedProgram::Source(String::from_utf8(payload).ok()?)
    };
    Some(Embedded { program, baked })
}
