//! `createDir(path, mode)` against another process that makes the same folder.

use super::create_dir;
use std::os::unix::fs::PermissionsExt;

/// A success means the folder is no wider than asked, whoever made it.
#[test]
fn a_folder_made_meanwhile_is_not_taken_for_ours() {
    let root = std::env::temp_dir().join(format!("phorj-dir-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let turn = std::sync::Barrier::new(2);
    let (mut lost, mut wide) = (0, 0);
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 0..4000 {
                turn.wait();
                let _ = std::fs::create_dir(root.join(i.to_string()));
            }
        });
        for i in 0..4000 {
            let dir = root.join(i.to_string());
            turn.wait();
            match create_dir(dir.to_str().unwrap(), 0o700) {
                Ok(_) => {
                    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
                    wide += usize::from(mode & 0o077 != 0);
                }
                Err(_) => lost += 1,
            }
        }
    });
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(wide, 0, "wider folders reported as made ({lost} refused)");
}
