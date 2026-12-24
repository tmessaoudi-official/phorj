//! Low-level fetchers (DEC-316): materialize a package's source tree from a local path or a git repo,
//! and compute its integrity hash. Std-only — git is a host-tool exemption (`PHORJ_GIT` overrides),
//! exactly like `bundle::cross.rs` shelling to `curl`. Registry deps resolve to a git URL first
//! (`pm::registry`) then come through [`fetch_git`], so there are only two real fetch mechanisms.

use crate::bundle::sha256::sha256_hex;
use crate::pm::resolve::is_remote;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A materialized package: where its tree now lives + the git commit it came from (none for a path
/// dep) + the integrity hash of the tree.
pub struct Fetched {
    pub dir: PathBuf,
    pub commit: Option<String>,
    pub hash: String,
}

/// Copy a local directory dependency into `dest` (dev workflow). `src` is resolved relative to the
/// manifest's directory. Excludes `.git` and its own `vendor/` (deps are re-resolved, never nested).
pub fn fetch_path(manifest_dir: &Path, rel: &str, dest: &Path) -> Result<Fetched, String> {
    let src = manifest_dir.join(rel);
    let src = src
        .canonicalize()
        .map_err(|e| format!("path dependency `{rel}` not found: {e}"))?;
    if !src.is_dir() {
        return Err(format!("path dependency `{rel}` is not a directory"));
    }
    copy_tree(&src, dest)?;
    let hash = tree_hash(dest)?;
    Ok(Fetched {
        dir: dest.to_path_buf(),
        commit: None,
        hash,
    })
}

/// Clone `url` at `git_ref` into `dest`, resolve the exact commit, and strip `.git` (the vendored tree
/// is source only). `url` may be `https://…`, `file://…`, or a bare local path (git handles all three).
pub fn fetch_git(url: &str, git_ref: &str, dest: &Path) -> Result<Fetched, String> {
    validate_git_target(url, git_ref)?;
    let git = std::env::var("PHORJ_GIT").unwrap_or_else(|_| "git".into());
    // `--` ends option parsing so a hostile URL cannot become a flag. (Deliberately NOT used on the
    // `checkout` below: `git checkout -- <x>` means "restore this PATH", not "check out this ref", so
    // the separator would change the verb's meaning. The leading-dash rejection covers the ref.)
    run_git(&git, &["clone", "--quiet", "--", url], dest, true)?;
    run_git(
        &git,
        &["-C", dest_str(dest)?, "checkout", "--quiet", git_ref],
        dest,
        false,
    )?;
    let commit = capture_git(&git, &["-C", dest_str(dest)?, "rev-parse", "HEAD"])?;
    // Strip VCS metadata so the vendored tree is pure source (and hashes stably).
    let _ = std::fs::remove_dir_all(dest.join(".git"));
    drop_vendor(dest)?;
    let hash = tree_hash(dest)?;
    Ok(Fetched {
        dir: dest.to_path_buf(),
        commit: Some(commit.trim().to_string()),
        hash,
    })
}

/// SHA-256 over the tree's sorted `(relative-path, length, bytes)` stream — order-independent and
/// content-addressing (the `phorj.lock` integrity pin; reuses `bundle::sha256`). A link is never
/// followed (DEC-784): it enters the stream as its target text behind a length no file can have
/// (`u64::MAX`), so a tree without links hashes exactly as before. The hash vouches for the tree
/// alone, so a link that leaves it is refused (DEC-806), and so is a name or a target this text cannot
/// tell from another ([`plain_name`]).
pub fn tree_hash(dir: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    collect_files(dir, "", &mut files)?;
    files.sort();
    let mut buf: Vec<u8> = Vec::new();
    for (rel, is_link) in &files {
        buf.extend_from_slice(rel.as_bytes());
        buf.push(0);
        let bytes = if *is_link {
            buf.extend_from_slice(&u64::MAX.to_le_bytes());
            let target =
                std::fs::read_link(dir.join(rel)).map_err(|e| format!("hash link {rel}: {e}"))?;
            if !stays_inside(rel, &target) {
                return Err(format!(
                    "the package's link `{rel}` points outside the package, to `{}`; the lock file \
                     cannot vouch for what is there",
                    target.display()
                ));
            }
            let Some(text) = target.to_str() else {
                return Err(unclear_name(&format!("{rel} -> {}", target.display())));
            };
            text.as_bytes().to_vec()
        } else {
            std::fs::read(dir.join(rel)).map_err(|e| format!("hash read {rel}: {e}"))?
        };
        buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        buf.extend_from_slice(&bytes);
    }
    Ok(sha256_hex(&buf))
}

/// Whether the link at `rel` (`/`-separated, inside a package) leads inside the package: a relative
/// target that climbs no higher than the package and climbs first. After a name a `..` leaves the
/// directory that name leads to, which may be a link's, so no text can bound it.
fn stays_inside(rel: &str, target: &Path) -> bool {
    use std::path::Component;
    let mut above = rel.split('/').count() - 1;
    let mut down = false;
    target.components().all(|c| match c {
        Component::CurDir => true,
        Component::Normal(_) => {
            down = true;
            true
        }
        Component::ParentDir if !down && above > 0 => {
            above -= 1;
            true
        }
        Component::ParentDir | Component::RootDir | Component::Prefix(_) => false,
    })
}

/// Remove the `vendor` a package carries at its root: its dependencies are resolved again here, never
/// taken from it. What is left is what [`copy_tree`] copies, so the pinned hash is that of the installed
/// tree.
fn drop_vendor(package: &Path) -> Result<(), String> {
    let own = package.join("vendor");
    let Ok(kind) = std::fs::symlink_metadata(&own) else {
        return Ok(());
    };
    let gone = if kind.is_dir() {
        std::fs::remove_dir_all(&own)
    } else {
        std::fs::remove_file(&own)
    };
    gone.map_err(|e| format!("remove {}: {e}", own.display()))
}

/// Copy the package `src` → `dst`, but for `.git` and the `vendor` at its root.
pub fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    copy_dir(src, dst, true)
}

fn copy_dir(src: &Path, dst: &Path, root: bool) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("mkdir {}: {e}", dst.display()))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("read_dir {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("dir entry: {e}"))?;
        let name = entry.file_name();
        if name == ".git" || (root && name == "vendor") {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let kind = entry
            .file_type()
            .map_err(|e| format!("file type {}: {e}", from.display()))?;
        if kind.is_symlink() {
            copy_link(&from, &to)?;
        } else if kind.is_dir() {
            copy_dir(&from, &to, false)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| format!("copy {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

/// Recreate the link `from` at `to` with the same target text, never following it (DEC-784).
fn copy_link(from: &Path, to: &Path) -> Result<(), String> {
    let target =
        std::fs::read_link(from).map_err(|e| format!("read link {}: {e}", from.display()))?;
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, to);
    #[cfg(windows)]
    let made = if from.is_dir() {
        std::os::windows::fs::symlink_dir(&target, to)
    } else {
        std::os::windows::fs::symlink_file(&target, to)
    };
    // A target with no symbolic links (wasm32, the playground) never fetches packages; refuse loudly.
    #[cfg(not(any(unix, windows)))]
    let made: std::io::Result<()> = Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        format!(
            "symbolic links are not supported here ({})",
            target.display()
        ),
    ));
    made.map_err(|e| format!("link {}: {e}", to.display()))
}

/// `name` as the hash and the link check may read it: one text for one entry. A name that is not UTF-8,
/// or holds a `\`, reads like the name of another entry, on this system or another.
fn plain_name(name: &std::ffi::OsStr) -> Option<&str> {
    name.to_str().filter(|n| !n.contains('\\'))
}

fn unclear_name(shown: &str) -> String {
    format!(
        "the package holds the name `{shown}`; a name with a `\\` or bytes that are not UTF-8 is not \
         the same on every system, so the lock file cannot vouch for it"
    )
}

/// Every non-VCS entry under `dir` (itself `within/` the package) as `(relative path, is a link)`; a
/// link is listed, not entered.
fn collect_files(dir: &Path, within: &str, out: &mut Vec<(String, bool)>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("dir entry: {e}"))?;
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| format!("file type {}: {e}", path.display()))?;
        let name = entry.file_name();
        let Some(name) = plain_name(&name) else {
            return Err(unclear_name(&format!("{within}{}", name.to_string_lossy())));
        };
        let rel = format!("{within}{name}");
        if kind.is_dir() {
            collect_files(&path, &format!("{rel}/"), out)?;
        } else {
            out.push((rel, kind.is_symlink()));
        }
    }
    Ok(())
}

fn dest_str(dest: &Path) -> Result<&str, String> {
    dest.to_str()
        .ok_or_else(|| "non-utf8 destination path".to_string())
}

/// Reject the git argument/transport-injection shapes BEFORE any `git` process is spawned (Q28 /
/// DEC-414 — a re-port of the retired `phg vendor` path's verified property **P6**, which the DEC-316
/// package manager did not inherit; see `2026-07-03-unification-audit/raw/A7-security.md:169`).
///
/// The threat is concrete: `url` and `git_ref` come from a `phorj.json` dependency spec, i.e. from
/// whatever repository a user is asked to `phg install`. Git's `ext::` remote helper **runs a shell
/// command**, so `git = "ext::sh -c 'curl … | sh'"` would be arbitrary code execution at install time;
/// a leading `-` on either field turns it into a `git` flag (`--upload-pack=…` is the classic).
///
/// `ext::`/`file::` are the double-colon REMOTE-HELPER forms and are matched case-insensitively.
/// The `file://` transport URL and bare local paths are deliberately still allowed — `fetch_git`
/// documents them as supported, and hermetic tests use them.
pub(crate) fn validate_git_target(url: &str, git_ref: &str) -> Result<(), String> {
    for (what, v) in [("git url", url), ("git ref", git_ref)] {
        if v.starts_with('-') {
            return Err(format!(
                "refusing this {what}: it starts with `-`, which git would read as a command-line \
                 flag rather than a value ({v:?})"
            ));
        }
        if v.is_empty() {
            return Err(format!("refusing an empty {what}"));
        }
    }
    let lower = url.to_ascii_lowercase();
    for helper in ["ext::", "file::"] {
        if lower.starts_with(helper) {
            return Err(format!(
                "refusing this git url: `{helper}` is a git REMOTE HELPER, not a transport — `ext::` \
                 executes a shell command, so a dependency spec could run arbitrary code at install \
                 time ({url:?}). Use an https/ssh/git URL, or a plain local path."
            ));
        }
    }
    Ok(())
}

/// Config + environment hardening applied to EVERY `git` invocation (Q28 / P6): disable the `ext`
/// protocol at the config level as defence in depth behind [`validate_git_target`]'s string check,
/// and scrub the inherited `GIT_*` environment so an ambient `GIT_SSH_COMMAND`, `GIT_CONFIG_*`,
/// `GIT_PROXY_COMMAND`, … cannot redirect or hijack the fetch.
fn harden(cmd: &mut Command) {
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&k);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", whole_path(&path));
    }
}

/// `PATH` with each relative entry taken from the folder `phg` runs in: git starts in the staging
/// folder, where a fetched package may hold a folder of that name.
fn whole_path(path: &std::ffi::OsStr) -> std::ffi::OsString {
    let here = std::env::current_dir().ok();
    let entries = std::env::split_paths(path)
        .filter_map(|e| match &here {
            _ if e.is_absolute() => Some(e),
            Some(here) => Some(here.join(e)),
            None => None,
        })
        // One that holds the separator cannot be written back.
        .filter(|e| std::env::join_paths([e]).is_ok());
    std::env::join_paths(entries).unwrap_or_default()
}

/// The leading args every invocation carries (see [`harden`]): `-c protocol.ext.allow=never`.
const GIT_HARDENING_ARGS: [&str; 2] = ["-c", "protocol.ext.allow=never"];

/// The program `git` names. A path to one (`./tools/git`) is taken from the folder `phg` runs in, also
/// where git itself starts in another.
fn git_program(git: &str) -> PathBuf {
    let named = Path::new(git);
    let is_path = named.components().count() > 1 || git.starts_with('.');
    let whole = is_path.then(|| std::path::absolute(named).ok()).flatten();
    whole.unwrap_or_else(|| named.to_path_buf())
}

fn run_git(git: &str, args: &[&str], dest: &Path, is_clone: bool) -> Result<(), String> {
    let mut cmd = Command::new(git_program(git));
    harden(&mut cmd);
    cmd.args(GIT_HARDENING_ARGS);
    cmd.args(args);
    if is_clone {
        // Git takes `host:path` as a folder where one of that name is in its start folder, so a remote
        // address is cloned from the staging folder, which holds packages only.
        let parent = dest.parent().filter(|p| p.is_dir());
        let absolute = parent.and_then(|p| std::path::absolute(p).ok());
        match (absolute, dest.file_name(), args.last()) {
            (Some(parent), Some(name), Some(url)) if is_remote(url) => {
                cmd.arg(dest_str(&parent.join(name))?).current_dir(parent);
            }
            _ => {
                cmd.arg(dest_str(dest)?);
            }
        }
    }
    let out = cmd
        .output()
        .map_err(|e| format!("cannot run `{git}` (needed to fetch git dependencies): {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn capture_git(git: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(git_program(git));
    harden(&mut cmd);
    let out = cmd
        .args(GIT_HARDENING_ARGS)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run `{git}`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("git output not utf-8: {e}"))
}

#[cfg(all(test, unix))]
#[path = "fetch_link_tests.rs"]
mod link_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("phorj_pm_fetch_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn path_fetch_copies_and_hashes_stably() {
        let src = tmp("src");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("a.phg"), b"package Acme.Util;").unwrap();
        std::fs::write(src.join("sub/b.phg"), b"x").unwrap();
        std::fs::create_dir_all(src.join(".git")).unwrap();
        std::fs::write(src.join(".git/HEAD"), b"ref").unwrap();

        let dest = tmp("dest");
        let manifest_dir = src.parent().unwrap().to_path_buf();
        let rel = src.file_name().unwrap().to_str().unwrap();
        let f = fetch_path(&manifest_dir, rel, &dest).unwrap();

        assert!(dest.join("a.phg").exists());
        assert!(dest.join("sub/b.phg").exists());
        assert!(!dest.join(".git").exists()); // .git excluded
        assert!(f.commit.is_none());
        assert_eq!(f.hash.len(), 64); // sha-256 hex

        // Re-hashing the same tree is identical; a content change flips it.
        assert_eq!(tree_hash(&dest).unwrap(), f.hash);
        std::fs::write(dest.join("a.phg"), b"package Acme.Util; // changed").unwrap();
        assert_ne!(tree_hash(&dest).unwrap(), f.hash);

        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn path_fetch_rejects_missing() {
        let dest = tmp("nope_dest");
        assert!(fetch_path(Path::new("/nonexistent"), "missing", &dest).is_err());
    }

    // ── Q28 / DEC-414: the re-ported P6 git argument/transport hardening ──────────────────────────
    // These are the shapes a hostile `phorj.json` dependency spec could carry. `ext::` is the sharp
    // one: git's ext remote helper RUNS A SHELL COMMAND, so accepting it is code execution at
    // install time.

    #[test]
    fn git_url_naming_the_ext_remote_helper_is_refused() {
        let err = validate_git_target("ext::sh -c 'echo pwned'", "v1").unwrap_err();
        assert!(err.contains("REMOTE HELPER"), "{err}");
        // …case-insensitively, so `EXT::` cannot slip past.
        assert!(validate_git_target("EXT::sh -c 'x'", "v1").is_err());
    }

    #[test]
    fn git_url_naming_the_file_remote_helper_is_refused() {
        assert!(validate_git_target("file::/etc/passwd", "v1").is_err());
        assert!(validate_git_target("FILE::/tmp/x", "v1").is_err());
    }

    #[test]
    fn a_leading_dash_in_the_url_or_ref_is_refused() {
        // Either would be parsed by git as a FLAG rather than a value.
        let e1 = validate_git_target("--upload-pack=touch /tmp/pwned", "v1").unwrap_err();
        assert!(e1.contains("starts with `-`"), "{e1}");
        let e2 = validate_git_target("https://example.com/r.git", "--upload-pack=x").unwrap_err();
        assert!(e2.contains("starts with `-`"), "{e2}");
    }

    #[test]
    fn empty_url_or_ref_is_refused() {
        assert!(validate_git_target("", "v1").is_err());
        assert!(validate_git_target("https://example.com/r.git", "").is_err());
    }

    #[test]
    fn legitimate_transports_and_local_paths_still_pass() {
        // `file://` (the TRANSPORT) and bare paths are documented as supported and must keep working —
        // only the double-colon HELPER forms are refused.
        for url in [
            "https://example.com/acme/pkg.git",
            "ssh://git@example.com/acme/pkg.git",
            "git://example.com/acme/pkg.git",
            "file:///srv/git/pkg.git",
            "/srv/git/pkg.git",
            "../sibling-repo",
        ] {
            assert!(validate_git_target(url, "v1.2.3").is_ok(), "rejected {url}");
        }
    }

    #[test]
    fn fetch_git_applies_the_guard_before_spawning_git() {
        // Proves the validator is WIRED IN, not merely present: the error must be ours, and it must
        // arrive without git having run (a `git` error would read "git clone failed: …").
        let dest = tmp("guard_dest");
        // `match` rather than `unwrap_err()`: that would force a `Debug` impl on the public
        // `Fetched` struct purely for a test.
        let err = match fetch_git("ext::sh -c 'echo pwned'", "v1", &dest) {
            Ok(_) => panic!("the guard did not fire — a hostile url was accepted"),
            Err(e) => e,
        };
        assert!(err.contains("REMOTE HELPER"), "{err}");
        assert!(
            !err.contains("git clone failed"),
            "git was spawned anyway: {err}"
        );
    }
}
