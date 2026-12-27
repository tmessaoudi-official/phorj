//! CLI handlers for the package manager verbs (DEC-316): `phg add/install/update/remove`. These are
//! the only network-capable commands besides `build --target`'s verified stub download
//! (`run`/`check`/`transpile` stay offline — Invariant 10). They
//! operate on the current directory as the project root (where `phorj.json` lives) and drive
//! `crate::pm::ops`.

use crate::pm::manifest::SourceSpec;
use crate::pm::ops::{self, InstallReport};
use crate::pm::semver::VersionReq;
use std::path::PathBuf;

fn root() -> Result<PathBuf, String> {
    std::env::current_dir().map_err(|e| format!("cannot determine the current directory: {e}"))
}

/// Dispatch a package-manager verb (with `build --target`'s stub download, the only
/// network-capable commands). `args` is everything after the subcommand.
///
/// There is no retired-alias arm: pre-1.0, a retired verb is simply an UNKNOWN verb (DEC-416), so the
/// old `vendor` name falls through to the `other =>` unknown-command error like any typo.
pub fn dispatch(cmd: &str, args: &[String]) -> Result<(), String> {
    let done = match cmd {
        "install" => cmd_install(),
        "update" => cmd_update(),
        "add" => cmd_add(args),
        "remove" => cmd_remove(args),
        other => Err(format!("unknown package command `{other}`")),
    };
    // An error quotes the manifest, the index, a package's file names, what git said: whatever their authors
    // wrote. A line after the first is set in, so that none reads as a message of `phg`.
    done.map_err(|e| crate::diagnostic::visible(&e).replace('\n', "\n  "))
}

/// `phg install` — fetch + vendor every dependency from `phorj.json`, reproducing `phorj.lock` when one
/// exists (a moved tag or a vanished version is an error until `phg update`).
pub fn cmd_install() -> Result<(), String> {
    report("Installed", &ops::install(&root()?)?);
    Ok(())
}

/// `phg update` — re-resolve from `phorj.json`, taking the newest satisfying versions.
pub fn cmd_update() -> Result<(), String> {
    report("Updated", &ops::update(&root()?)?);
    Ok(())
}

/// `phg remove <Publisher/Name>` — drop a dependency + its vendored tree, then re-resolve.
pub fn cmd_remove(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or("usage: phg remove <Publisher/Name>")?;
    report("Removed; remaining", &ops::remove(&root()?, name)?);
    Ok(())
}

/// `phg add <Publisher/Name>[@version] [--git <url> --ref <tag>] [--path <dir>]` — add a dependency
/// then install. With no source flags a bare `Name` uses `*`, `Name@^1.2` a registry constraint.
pub fn cmd_add(args: &[String]) -> Result<(), String> {
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut git: Option<String> = None;
    let mut git_ref: Option<String> = None;
    let mut path: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--git" => {
                git = Some(take(args, &mut i, "--git")?);
            }
            "--ref" => {
                git_ref = Some(take(args, &mut i, "--ref")?);
            }
            "--path" => {
                path = Some(take(args, &mut i, "--path")?);
            }
            flag if flag.starts_with('-') => return Err(format!("unknown flag `{flag}`")),
            positional => {
                if name.is_some() {
                    return Err(format!("unexpected argument `{positional}`"));
                }
                // `Name@version` splits the registry constraint off the name.
                match positional.split_once('@') {
                    Some((n, v)) => {
                        name = Some(n.to_string());
                        version = Some(v.to_string());
                    }
                    None => name = Some(positional.to_string()),
                }
            }
        }
        i += 1;
    }

    let name = name.ok_or(
        "usage: phg add <Publisher/Name>[@version] [--git <url> --ref <tag>] [--path <dir>]",
    )?;
    let source = build_source(&name, version, git, git_ref, path)?;
    report("Added; installed", &ops::add(&root()?, &name, source)?);
    Ok(())
}

fn build_source(
    name: &str,
    version: Option<String>,
    git: Option<String>,
    git_ref: Option<String>,
    path: Option<String>,
) -> Result<SourceSpec, String> {
    match (path, git) {
        (Some(_), Some(_)) => Err("`--path` and `--git` are mutually exclusive".to_string()),
        (Some(p), None) => Ok(SourceSpec::Path(p)),
        (None, Some(url)) => {
            let git_ref =
                git_ref.ok_or_else(|| format!("`--git` for `{name}` needs a `--ref <tag>`"))?;
            Ok(SourceSpec::Git { url, git_ref })
        }
        (None, None) => {
            let req = VersionReq::parse(version.as_deref().unwrap_or("*"))?;
            Ok(SourceSpec::Registry(req))
        }
    }
}

fn take(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("`{flag}` needs a value"))
}

fn report(verb: &str, rep: &InstallReport) {
    if rep.installed.is_empty() {
        super::write_stdout(&format!("{verb}: no dependencies.\n"));
        return;
    }
    let mut text = format!("{verb} {} package(s):\n", rep.installed.len());
    for p in &rep.installed {
        text.push_str(&format!("  {p}\n"));
    }
    super::write_stdout(&text);
}
