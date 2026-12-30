//! Reading a file or stdin into memory: the size is not the program's, so each growth asks first
//! (DEC-778). The outer `Err` is the fault for no memory, the inner one what the system said.

use crate::value::alloc;
use std::io::{self, BufRead, Read};

/// Everything `r` still gives, about `expected` bytes.
pub(crate) fn read_all(r: &mut impl Read, expected: usize) -> Result<io::Result<Vec<u8>>, String> {
    const STEP: usize = 8 << 10;
    // One more than expected: a full buffer is not the end. A file that names no size gets a whole step, since
    // some of the system's own give the start of their text at the first read and nothing at the next.
    let first = if expected == 0 {
        STEP
    } else {
        expected.saturating_add(1)
    };
    let mut out = alloc::vec(first)?;
    loop {
        let room = out.capacity() - out.len();
        match r.by_ref().take(room as u64).read_to_end(&mut out) {
            Ok(n) if n < room => {
                if expected == 0 {
                    out.shrink_to_fit();
                }
                return Ok(Ok(out));
            }
            Ok(_) => alloc::reserve(&mut out, STEP)?,
            Err(e) => return Ok(Err(e)),
        }
    }
}

/// The contents of the file at `path`.
pub(crate) fn read_file(path: &str) -> Result<io::Result<Vec<u8>>, String> {
    let opened = std::fs::File::open(path).and_then(|f| Ok((f.metadata()?.len(), f)));
    match opened {
        Ok((size, mut f)) => read_all(&mut f, usize::try_from(size).unwrap_or(usize::MAX)),
        Err(e) => Ok(Err(e)),
    }
}

/// `BufRead::read_until(b'\n')`: the bytes of one line at the end of `out`, and how many they are.
pub(crate) fn read_line(
    r: &mut impl BufRead,
    out: &mut Vec<u8>,
) -> Result<io::Result<usize>, String> {
    let start = out.len();
    loop {
        // One step adds no more than what is buffered: with room for that a line asks for nothing.
        let ahead = match r.fill_buf() {
            Ok(buffered) => buffered.len(),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Ok(Err(e)),
        };
        if out.capacity() - out.len() < ahead {
            alloc::reserve(out, ahead)?;
        }
        match r.by_ref().take(ahead as u64).read_until(b'\n', out) {
            Ok(n) if n == 0 || out.last() == Some(&b'\n') => return Ok(Ok(out.len() - start)),
            Ok(_) => {}
            Err(e) => return Ok(Err(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_all_gives_the_whole_input_whatever_size_was_expected() {
        for size in [0, 1, 31, 32, 33, 8191, 8192, 8193, 100_000] {
            let input: Vec<u8> = (0..size).map(|i| i as u8).collect();
            for expected in [0, 1, size, size + 1, size / 2, 2 * size] {
                let got = read_all(&mut input.as_slice(), expected).unwrap().unwrap();
                assert!(got == input, "{size} bytes, {expected} expected");
            }
        }
    }

    /// Files of `/proc/sys` say they are empty and give all of their text to one read only.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_of_the_system_is_read_whole() {
        let path = "/proc/sys/kernel/pid_max";
        let ours = read_file(path).unwrap().unwrap();
        assert_eq!(ours, std::fs::read(path).unwrap());
        assert!(ours.len() > 2 && ours.capacity() < 64, "{ours:?}");
    }

    /// An input whose size nobody knew: each growth asks.
    #[test]
    fn an_input_larger_than_the_memory_is_refused() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        static FREE: AtomicUsize = AtomicUsize::new(64 << 20);
        // Each look finds half of what the last one found.
        alloc::on_machine(|| FREE.fetch_sub(FREE.load(Relaxed) / 2, Relaxed));
        let full = Err(crate::value::faults::FAULT_OUT_OF_MEMORY.to_string());
        let mut endless = io::BufReader::new(io::repeat(b'x').take(200 << 20));
        assert_eq!(read_all(&mut endless, 0).map(|_| ()), full);
        let mut line = Vec::new();
        assert_eq!(read_line(&mut endless, &mut line).map(|_| ()), full);
    }

    #[test]
    fn read_line_gives_the_lines_the_std_one_gives() {
        for unit in ["a\n", "\n", "abc", "ab\r\n", "0123456789abcdef"] {
            for n in [0, 1, 2, 7, 300] {
                let input = unit.repeat(n);
                let (mut ours, mut std) = (io::Cursor::new(&input), io::Cursor::new(&input));
                loop {
                    let (mut a, mut b) = (Vec::new(), Vec::new());
                    let read = read_line(&mut ours, &mut a).unwrap().unwrap();
                    assert_eq!(read, std.read_until(b'\n', &mut b).unwrap());
                    assert_eq!(a, b);
                    if read == 0 {
                        break;
                    }
                }
            }
        }
    }
}
