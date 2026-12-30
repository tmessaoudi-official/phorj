//! Process memory sampling for `phg benchmark`. std-only and Linux-only: it reads
//! `/proc/self/status` (`VmRSS` = current resident set, `VmHWM` = peak resident set) and resets the
//! kernel's peak high-water mark through `/proc/self/clear_refs`. Every function returns an
//! `Option` (or is a silent no-op) when `/proc` is unavailable — non-Linux hosts, sandboxes, the
//! cross-built Windows/macOS binaries — so `bench` reports "memory: unavailable on this platform"
//! rather than failing. No crates, no `unsafe`: just a file read and a file write (EV-7 spirit —
//! a missing or malformed `/proc` entry yields `None`, never a panic).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// Current resident set size in KiB (`VmRSS` from `/proc/self/status`), or `None` when the file is
/// unreadable or lacks the field (i.e. not running on Linux).
#[must_use]
pub fn current_rss_kb() -> Option<u64> {
    read_status_field("VmRSS:")
}

/// Peak resident set size in KiB (`VmHWM` from `/proc/self/status`), or `None` when unavailable.
/// The kernel tracks this as a monotonic high-water mark; [`reset_peak_rss`] rewinds it so a later
/// phase's peak can be attributed independently of earlier ones.
#[must_use]
pub fn peak_rss_kb() -> Option<u64> {
    read_status_field("VmHWM:")
}

/// Reset the kernel's peak-RSS high-water mark (`VmHWM`) down to the current `VmRSS` by writing `5`
/// to `/proc/self/clear_refs` (supported since Linux 4.0). This lets `bench` measure the peak
/// *growth* a single phase causes rather than the whole process's lifetime peak. A silent no-op
/// when the file is absent or unwritable — the write error is intentionally discarded.
pub fn reset_peak_rss() {
    let _ = std::fs::write("/proc/self/clear_refs", "5\n");
}

/// Parse one `Key:\t<number> kB` line out of `/proc/self/status`, returning the number (KiB).
/// `prefix` includes the trailing colon (e.g. `"VmRSS:"`). `None` if the file or field is missing
/// or the value doesn't parse.
fn read_status_field(prefix: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    // The value is like "\t   12345 kB" — the first whitespace-delimited token is the number.
    first_number(&status, prefix)
}

/// How much address space `stat` (`/proc/self/stat`) says this process has, in bytes. `/proc/self/status` says it
/// too, but after the groups of the user, which can be thousands.
fn address_space(stat: &str) -> Option<u64> {
    let (_, rest) = stat.rsplit_once(')')?; // the name of the program can hold anything
    rest.split_whitespace().nth(20)?.parse().ok()
}

/// Room for a file of `/proc` or of a cgroup, or for the part of it that is looked at.
const ROOM: [u8; 8192] = [0; 8192];

/// What `path` holds, in `room`. Not on the heap: the allocator keeps small freed pieces for the next small
/// request, and one of them above the blocks a large value was in keeps all of those from going back to the
/// machine. The memory is looked at while such a value grows, so the pieces would be just there.
fn read<'a>(path: &std::path::Path, room: &'a mut [u8]) -> Option<&'a str> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut len = 0;
    while len < room.len() {
        match std::io::Read::read(&mut file, &mut room[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let text = &room[..len];
    match std::str::from_utf8(text) {
        Ok(text) => Some(text),
        Err(e) => std::str::from_utf8(&text[..e.valid_up_to()]).ok(),
    }
}

/// The number that follows `key` at the start of a line.
fn first_number(text: &str, key: &str) -> Option<u64> {
    let rest = text.lines().find_map(|l| l.strip_prefix(key))?;
    rest.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
thread_local! {
    /// How often [`available_bytes`] read `/proc` on this thread: a loop must not do it per step.
    pub(crate) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The memory a new allocation can use without the kernel ending a process for it, in bytes: what the
/// machine can give now (free, reclaimable cache and swap), or what is left of this process's cgroup
/// limit (a container) or address-space limit (`ulimit -v`) when that is lower. `None` when `/proc` does
/// not say.
#[must_use]
pub fn available_bytes() -> Option<u64> {
    #[cfg(test)]
    READS.with(|n| n.set(n.get() + 1));
    let mut room = ROOM;
    let info = read("/proc/meminfo".as_ref(), &mut room)?;
    let swap = first_number(info, "SwapFree:").unwrap_or(0) * 1024;
    let machine = first_number(info, "MemAvailable:")? * 1024 + swap;
    let limits = [own_cgroup_available(swap), address_space_available()];
    Some(limits.into_iter().flatten().fold(machine, u64::min))
}

/// What glibc needs to begin the next block of small values: 64 MB, aligned by asking for twice as much.
/// Without it each value gets a page of its own, about a hundred times what it is.
const NEXT_BLOCK: u64 = if cfg!(target_env = "gnu") {
    128 << 20
} else {
    0
};

/// What the soft address-space limit leaves besides [`NEXT_BLOCK`]; `None` when it is unlimited.
fn address_space_available() -> Option<u64> {
    let mut room = ROOM;
    let limits = read("/proc/self/limits".as_ref(), &mut room)?;
    let limit = first_number(limits, "Max address space")?; // `unlimited` does not parse
    let mut room = ROOM;
    let used = address_space(read("/proc/self/stat".as_ref(), &mut room)?)?;
    Some(limit.saturating_sub(used + NEXT_BLOCK))
}

/// The files of a cgroup (v2) that say what it may use and uses.
struct Cgroup {
    max: PathBuf,
    current: PathBuf,
    stat: PathBuf,
    swap_max: PathBuf,
    swap_current: PathBuf,
}

/// The cgroup `own` and those above it, up to `root`: in a container the root has the limit.
fn cgroups(root: &Path, own: &Path) -> Vec<Cgroup> {
    own.ancestors()
        .take_while(|d| d.starts_with(root))
        .map(|d| Cgroup {
            max: d.join("memory.max"),
            current: d.join("memory.current"),
            stat: d.join("memory.stat"),
            swap_max: d.join("memory.swap.max"),
            swap_current: d.join("memory.swap.current"),
        })
        .collect()
}

thread_local! {
    /// The cgroups of this process, and what `/proc/self/cgroup` said when they were made.
    static CGROUPS: RefCell<(String, Vec<Cgroup>)> = const { RefCell::new((String::new(), Vec::new())) };
}

/// [`cgroup_available`] for this process.
fn own_cgroup_available(swap: u64) -> Option<u64> {
    let mut room = ROOM;
    let own = read("/proc/self/cgroup".as_ref(), &mut room)?;
    let look = |kept: &RefCell<(String, Vec<Cgroup>)>| {
        let mut kept = kept.borrow_mut();
        if kept.0 != own {
            let path = own.lines().find_map(|l| l.strip_prefix("0::/"));
            let root = Path::new("/sys/fs/cgroup");
            let all = path.map(|path| cgroups(root, &root.join(path)));
            *kept = (own.to_string(), all.unwrap_or_default());
        }
        cgroup_available(&kept.1, swap)
    };
    CGROUPS.try_with(look).ok()? // a thread that is ending has none
}

/// What the tightest memory limit of `all` leaves, counting the file cache it can drop and what it may still
/// move to swap, of which the machine has `swap` bytes; `None` when no limit is set. `all` has the inner
/// cgroups first, and what one may move to swap is limited by those above it as well, with or without a limit
/// on their memory.
fn cgroup_available(all: &[Cgroup], swap: u64) -> Option<u64> {
    let number = |file: &Path| -> Option<u64> {
        let mut room = [0; 64];
        read(file, &mut room)?.trim().parse().ok() // `max` (no limit) does not parse
    };
    let mut swap = swap;
    all.iter()
        .rev()
        .filter_map(|c| {
            if let Some(most) = number(&c.swap_max) {
                let used = number(&c.swap_current).unwrap_or(0);
                swap = swap.min(most.saturating_sub(used));
            }
            let left = number(&c.max)?.saturating_sub(number(&c.current)?);
            let mut room = ROOM;
            let stat = read(&c.stat, &mut room).unwrap_or_default();
            let cache = ["inactive_file ", "active_file "]
                .map(|key| first_number(stat, key).unwrap_or(0))
                .iter()
                .sum();
            Some(left.saturating_add(cache).saturating_add(swap))
        })
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service with a memory limit goes on in swap when it may: what fits there is not refused.
    #[test]
    fn a_cgroup_leaves_memory_cache_and_swap() {
        let root = std::env::temp_dir().join(format!("phorj-cgroup-{}", std::process::id()));
        let inner = root.join("app.service");
        std::fs::create_dir_all(&inner).unwrap();
        let set = |dir: &std::path::Path, files: &[(&str, &str)]| {
            for (name, text) in files {
                std::fs::write(dir.join(name), format!("{text}\n")).unwrap();
            }
        };
        assert_eq!(
            cgroup_available(&cgroups(&root, &inner), 700),
            None,
            "no limit"
        );
        set(
            &inner,
            &[
                ("memory.max", "1000"),
                ("memory.current", "900"),
                ("memory.stat", "anon 5\ninactive_file 20\nactive_file 3"),
            ],
        );
        assert_eq!(
            cgroup_available(&cgroups(&root, &inner), 700),
            Some(823),
            "swap not counted there"
        );
        set(
            &inner,
            &[("memory.swap.max", "max"), ("memory.swap.current", "50")],
        );
        assert_eq!(cgroup_available(&cgroups(&root, &inner), 700), Some(823));
        set(&inner, &[("memory.swap.max", "300")]);
        assert_eq!(cgroup_available(&cgroups(&root, &inner), 700), Some(373));
        assert_eq!(
            cgroup_available(&cgroups(&root, &inner), 40),
            Some(163),
            "the machine has less"
        );
        set(&inner, &[("memory.swap.max", "0")]);
        assert_eq!(
            cgroup_available(&cgroups(&root, &inner), 700),
            Some(123),
            "none allowed"
        );
        set(&inner, &[("memory.swap.max", "max")]);
        set(
            &root,
            &[("memory.swap.max", "60"), ("memory.swap.current", "20")],
        );
        assert_eq!(
            cgroup_available(&cgroups(&root, &inner), 700),
            Some(163),
            "the one above limits the swap only"
        );
        set(&root, &[("memory.max", "500"), ("memory.current", "490")]);
        assert_eq!(
            cgroup_available(&cgroups(&root, &inner), 0),
            Some(10),
            "the one above is tighter"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_address_space_is_what_the_status_says() {
        let odd = format!("7 (a) b ( c) R {}4096 9 9", "1 ".repeat(19));
        assert_eq!(address_space(&odd), Some(4096));
        assert_eq!(address_space("7 (a) R 1"), None);
        if cfg!(target_os = "linux") {
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
            let (here, there) = (
                address_space(&stat).unwrap(),
                read_status_field("VmSize:").unwrap() * 1024,
            );
            assert!(here.abs_diff(there) < 1 << 30, "{here} {there}"); // other tests take memory meanwhile
        }
    }

    #[test]
    fn rss_fields_are_readable_on_linux() {
        if cfg!(target_os = "linux") {
            // A running process always has a non-zero resident set and a recorded peak.
            assert!(current_rss_kb().is_some_and(|kb| kb > 0));
            assert!(peak_rss_kb().is_some_and(|kb| kb > 0));
        }
    }

    #[test]
    fn reset_peak_never_panics() {
        // Must be safe on every platform, including where /proc/self/clear_refs is absent.
        reset_peak_rss();
    }

    #[test]
    fn peak_is_at_least_current() {
        // The kernel guarantees `VmHWM >= VmRSS` only *within a single snapshot* of
        // `/proc/self/status`. `current_rss_kb()` and `peak_rss_kb()` do two separate reads, and
        // cargo runs these tests in parallel threads of one process — a sibling allocating (raising
        // the shared VmRSS) or calling `reset_peak_rss` (lowering the shared VmHWM) between the two
        // reads can make `peak < cur` even though the invariant always holds per-snapshot. So read
        // both fields from ONE snapshot here.
        let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
            return; // non-Linux / no procfs — nothing to assert
        };
        let field = |prefix: &str| -> Option<u64> {
            status.lines().find_map(|l| {
                l.strip_prefix(prefix)
                    .and_then(|r| r.split_whitespace().next())
                    .and_then(|n| n.parse().ok())
            })
        };
        if let (Some(cur), Some(peak)) = (field("VmRSS:"), field("VmHWM:")) {
            assert!(peak >= cur, "VmHWM {peak} < VmRSS {cur}");
        }
    }
}
