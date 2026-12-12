use super::*;

fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-tzn-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn zone_file_reads_a_regular_file_and_nothing_else() {
    let dir = scratch("kinds");
    let file = dir.join("z");
    std::fs::write(&file, b"TZif").unwrap();
    assert_eq!(zone_file(file.to_str().unwrap()), Some(b"TZif".to_vec()));
    assert_eq!(zone_file(dir.to_str().unwrap()), None, "a folder");
    assert_eq!(zone_file(dir.join("absent").to_str().unwrap()), None);
    #[cfg(unix)]
    assert_eq!(zone_file("/dev/zero"), None, "a device is never read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zone_file_refuses_a_file_over_the_cap() {
    let dir = scratch("cap");
    let at = dir.join("at");
    let over = dir.join("over");
    std::fs::write(&at, vec![0u8; ZONE_FILE_CAP as usize]).unwrap();
    std::fs::write(&over, vec![0u8; ZONE_FILE_CAP as usize + 1]).unwrap();
    assert_eq!(
        zone_file(at.to_str().unwrap()).map(|b| b.len()),
        Some(ZONE_FILE_CAP as usize)
    );
    assert_eq!(zone_file(over.to_str().unwrap()), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn zone_file_never_opens_a_fifo() {
    let dir = scratch("fifo");
    let fifo = dir.join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !made {
        eprintln!("SKIP: mkfifo is not available");
        return;
    }
    // Opening a FIFO for reading blocks until a writer comes; a kind check first returns at once.
    let (tx, rx) = std::sync::mpsc::channel();
    let path = fifo.to_str().unwrap().to_string();
    std::thread::spawn(move || {
        let _ = tx.send(zone_file(&path));
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(10));
    assert_eq!(got, Ok(None), "zone_file must not wait on a FIFO");
    let _ = std::fs::remove_dir_all(&dir);
}
