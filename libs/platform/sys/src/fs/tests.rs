use super::*;
use std::{os::unix::fs::symlink, process::Command};

fn scratch(name: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("stilra-sys-fs-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

#[test]
fn only_regular_files_open_and_devices_and_fifos_are_rejected() {
    let directory = scratch("regular");
    let file = directory.join("file");
    let fifo = directory.join("fifo");
    let device_link = directory.join("device");
    let file_link = directory.join("link");

    fs::write(&file, b"data").unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    symlink("/dev/null", &device_link).unwrap();
    symlink(&file, &file_link).unwrap();

    assert_eq!(read_regular_limited(&file, 16).unwrap(), b"data");
    assert_eq!(read_regular_limited(&file_link, 16).unwrap(), b"data");
    assert!(open_regular(&file).is_ok());

    for path in [Path::new("/dev/null"), &fifo, &device_link, &directory] {
        let error = open_regular_follow_links(path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{path:?}");
        assert!(read_regular_limited(path, 16).is_err());
    }

    for path in [&file_link, &device_link] {
        assert!(open_regular(path).is_err(), "{path:?}");
    }

    fs::remove_dir_all(directory).unwrap();
}
