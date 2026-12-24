//! Catching SIGHUP, SIGINT and SIGTERM. `serve` catches all three. A checkpoint of a program leaves alone
//! each one the parent set to be ignored (`nohup`, a script's `&`) and catches the others (DEC-663,
//! DEC-877).
//!
//! Which ones the parent ignored is read from `/proc/self/status`: every other way to ask is `unsafe`.
//! Without that file (macOS, Windows, no `/proc`) `ctrlc` installs the three together, or none when the
//! parent ignored one of them.

use super::{signal_came, CAUGHT};
use std::sync::atomic::Ordering;

/// The bits of [`CAUGHT`] when nothing is left to catch.
const ALL: u8 = 0b111;

/// Catch what is not caught yet; `true` when nothing is left to catch.
pub(super) fn catch(overwrite: bool) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    if let Some(done) = one_by_one(overwrite)? {
        return Ok(done);
    }
    together(overwrite)
}

/// `None` when the system does not say what the parent ignored.
#[cfg(target_os = "linux")]
fn one_by_one(overwrite: bool) -> Result<Option<bool>, String> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let ignored = if overwrite {
        0
    } else {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        match ignored_signals(&status) {
            Some(set) => set,
            None => return Ok(None),
        }
    };
    let caught = CAUGHT.load(Ordering::SeqCst);
    let mut now = caught;
    let mut take = Vec::new();
    for (i, signal) in [SIGHUP, SIGINT, SIGTERM].into_iter().enumerate() {
        let bit = 1 << i;
        if caught & bit == 0 && ignored & (1 << (signal - 1)) == 0 {
            now |= bit;
            take.push(signal);
        }
    }
    if !take.is_empty() {
        let mut signals = signal_hook::iterator::Signals::new(take).map_err(|e| e.to_string())?;
        std::thread::Builder::new()
            .name("signals".into())
            .spawn(move || signals.forever().for_each(|_| signal_came()))
            .map_err(|e| e.to_string())?;
    }
    CAUGHT.store(now, Ordering::SeqCst);
    Ok(Some(now == ALL))
}

/// The `SigIgn` line of `/proc/<pid>/status`: bit `n - 1` is signal `n`.
#[cfg(target_os = "linux")]
fn ignored_signals(status: &str) -> Option<u64> {
    let set = status.lines().find_map(|l| l.strip_prefix("SigIgn:"))?;
    u64::from_str_radix(set.trim(), 16).ok()
}

fn together(overwrite: bool) -> Result<bool, String> {
    let done = if overwrite {
        ctrlc::set_handler(signal_came)
    } else {
        ctrlc::try_set_handler(signal_came)
    };
    match done {
        Ok(()) => {
            CAUGHT.store(ALL, Ordering::SeqCst);
            Ok(true)
        }
        Err(ctrlc::Error::MultipleHandlers) if !overwrite => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::ignored_signals;

    #[test]
    fn the_ignored_signals_are_read_or_unknown() {
        let status =
            "Name:\tphg\nSigBlk:\t0000000000000000\nSigIgn:\t0000000000001001\nSigCgt:\t0\n";
        assert_eq!(ignored_signals(status), Some(0x1001));
        assert_eq!(ignored_signals("SigIgn:\t0000000000000000"), Some(0));
        for unknown in ["", "Name:\tphg\n", "SigIgn:\tzz\n"] {
            assert_eq!(ignored_signals(unknown), None, "{unknown:?}");
        }
    }
}
