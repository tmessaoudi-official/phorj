//! How the package manager runs `git`: which program, in what environment, and for how long.

use crate::pm::fetch::dest_str;
use crate::pm::resolve::is_remote;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// Config + environment hardening applied to EVERY `git` invocation (Q28 / P6): disable the `ext`
/// protocol at the config level as defence in depth behind [`validate_git_target`]'s string check,
/// and scrub the inherited `GIT_*` environment so an ambient `GIT_SSH_COMMAND`, `GIT_CONFIG_*`,
/// `GIT_PROXY_COMMAND`, … cannot redirect or hijack the fetch.
fn harden(cmd: &mut Command) {
    for (k, v) in std::env::vars_os() {
        // `GIT_TERMINAL_PROMPT=0` can only keep git from asking for a password.
        if k == "GIT_TERMINAL_PROMPT" && v == "0" {
            continue;
        }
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

/// The leading args every invocation carries: no `ext` protocol (see [`harden`]), and an end to an HTTP
/// transfer that has moved nothing for a minute. That does not act before the TLS handshake is done, which
/// curl gives five minutes.
const GIT_HARDENING_ARGS: [&str; 6] = [
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "http.lowSpeedLimit=1",
    "-c",
    "http.lowSpeedTime=60",
];

/// How long one git command may take, in seconds, unless `PHORJ_GIT_TIMEOUT` says otherwise.
const LIMIT: u64 = 600;

/// The seconds a git command may take: `PHORJ_GIT_TIMEOUT`, a whole number above 0.
fn limit() -> Result<Duration, String> {
    let Some(given) = std::env::var_os("PHORJ_GIT_TIMEOUT") else {
        return Ok(Duration::from_secs(LIMIT));
    };
    given
        .to_str()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|s| *s > 0)
        .map(|s| Duration::from_secs(s.into()))
        .ok_or_else(|| {
            format!(
                "PHORJ_GIT_TIMEOUT takes a whole number of seconds from 1 to {}",
                u32::MAX
            )
        })
}

/// Run `cmd` and give back what it wrote to standard output. A server that takes the connection and says
/// nothing would hold `git` for good (`git://` and ssh have no limit of their own), so the command is
/// stopped after [`limit`].
fn answer(git: &str, args: &[&str], mut cmd: Command) -> Result<Vec<u8>, String> {
    let verb = verb(args);
    let limit = limit()?;
    let end = Instant::now() + limit;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run `{git}` (needed to fetch git dependencies): {e}"))?;
    let out = reader(child.stdout.take());
    let err = reader(child.stderr.take());
    // Both pipes are read to their end: `git`, and what it started, is done then. After the limit the
    // readers are left alone: a helper that `git` started (`ssh`, `git remote-https`) holds the pipes until its connection ends.
    let left = |end: Instant| end.saturating_duration_since(Instant::now());
    let both = out
        .recv_timeout(left(end))
        .and_then(|o| err.recv_timeout(left(end)).map(|e| (o, e)));
    let ended = both.map(|both| (both, status_by(&mut child, end)));
    let Ok(((out, err), Some(status))) = ended else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!(
            "git {verb} was stopped: it took longer than {} seconds. Is the server answering? \
             PHORJ_GIT_TIMEOUT sets another limit, in seconds",
            limit.as_secs()
        ));
    };
    let status = status.map_err(|e| format!("git {verb}: {e}"))?;
    if !status.success() {
        return Err(format!(
            "git {verb} failed: {}",
            String::from_utf8_lossy(&err).trim()
        ));
    }
    Ok(out)
}

/// The git command `args` run. `-C <folder>` comes before it.
fn verb<'a>(args: &[&'a str]) -> &'a str {
    let at = if args.first() == Some(&"-C") { 2 } else { 0 };
    args.get(at).copied().unwrap_or("")
}

/// How `child` ended, or `None` when it still runs at `end`. Its pipes are closed, so it is about to end.
fn status_by(child: &mut Child, end: Instant) -> Option<std::io::Result<ExitStatus>> {
    loop {
        match child.try_wait() {
            Ok(None) if Instant::now() >= end => return None,
            Ok(None) => std::thread::sleep(Duration::from_millis(2)),
            Ok(Some(status)) => return Some(Ok(status)),
            Err(e) => return Some(Err(e)),
        }
    }
}

/// Read `pipe` to its end beside the caller, so that neither pipe fills up while the other is read.
fn reader(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        if let Some(mut pipe) = pipe {
            // A pipe that cannot be read ends what there is to show; the exit status decides.
            let _ = pipe.read_to_end(&mut all);
        }
        let _ = send.send(all);
    });
    receive
}

/// The program `git` names. A path to one (`./tools/git`) is taken from the folder `phg` runs in, also
/// where git itself starts in another.
fn git_program(git: &str) -> PathBuf {
    let named = Path::new(git);
    let is_path = named.components().count() > 1 || git.starts_with('.');
    let whole = is_path.then(|| std::path::absolute(named).ok()).flatten();
    whole.unwrap_or_else(|| named.to_path_buf())
}

pub(super) fn run_git(git: &str, args: &[&str], dest: &Path, is_clone: bool) -> Result<(), String> {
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
    answer(git, args, cmd).map(drop)
}

pub(super) fn capture_git(git: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(git_program(git));
    harden(&mut cmd);
    cmd.args(GIT_HARDENING_ARGS).args(args);
    let out = answer(git, args, cmd)?;
    String::from_utf8(out).map_err(|e| format!("git output not utf-8: {e}"))
}

#[cfg(test)]
mod tests {
    use super::verb;

    #[test]
    fn the_command_is_named_by_its_place() {
        assert_eq!(verb(&["clone", "--quiet", "https://x/y"]), "clone");
        assert_eq!(
            verb(&["-C", "clone", "checkout", "--quiet", "clone"]),
            "checkout"
        );
        assert_eq!(verb(&["-C", "x"]), "");
        assert_eq!(verb(&[]), "");
    }
}
