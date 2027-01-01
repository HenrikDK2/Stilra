#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::compress::{ArchiveFormat, Compression, Levels};
use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt};

fn names(count: usize) -> Vec<PathBuf> {
    let mut paths: Vec<_> = (0..count)
        .map(|i| PathBuf::from(format!("./{i:0238}")))
        .collect();
    paths.extend(["./-C", "./@archive", "./two\nlines"].map(PathBuf::from));
    paths.push(PathBuf::from(OsStr::from_bytes(b"./native\xff")));
    paths
}

#[test]
fn thousands_of_native_names_use_a_private_list_instead_of_argv() {
    let members = names(9000);
    let mut cmd = Command::new("bsdtar");
    append(&mut cmd, &members, &Progress::default()).unwrap();
    let args: Vec<_> = cmd.get_args().collect();
    assert_eq!(args.len(), 3);
    assert_eq!(&args[..2], ["--null", "-T"]);
    let bytes = fs::read(args[2]).unwrap();
    assert!(bytes.ends_with(&[0]));
    assert!(
        bytes[..bytes.len() - 1]
            .split(|b| *b == 0)
            .eq(members.iter().map(|name| name.as_os_str().as_bytes()))
    );
}

#[test]
fn small_selection_and_custom_wrappers_keep_direct_arguments() {
    for (program, count) in [("bsdtar", 2), ("wrapper", 9000)] {
        let mut cmd = Command::new(program);
        let members = names(count);
        append(&mut cmd, &members, &Progress::default()).unwrap();
        let mut args = cmd.get_args();
        assert_eq!(args.next(), Some(OsStr::new("--")));
        assert!(args.eq(members.iter().map(|p| p.as_os_str())));
    }
}

#[test]
fn cancellation_prevents_list_delivery() {
    let mut cmd = Command::new("/usr/bin/bsdtar");
    let progress = Progress::default();
    progress.cancel();
    assert_eq!(
        append(&mut cmd, &names(350), &progress).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(cmd.get_args().len(), 0);
}

#[test]
fn bsdtar_round_trips_large_selections_including_option_like_names() {
    let scratch =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".member-list-")
            .unwrap();
    let root = scratch.path();
    let members = names(300);
    let sources: Vec<_> = members.iter().map(|name| root.join(name)).collect();
    for source in &sources {
        fs::write(source, "payload").unwrap();
    }
    let config = root.join("config");
    fs::write(&config, "").unwrap();
    let job = Compression {
        sources,
        parent: root.into(),
        destination: root.into(),
        name: "test".into(),
        format: ArchiveFormat::Tar,
        levels: Levels::default(),
        archiver: vec!["bsdtar".into()],
        config,
        password: None,
    };
    job.run(&Progress::default()).unwrap();
    let out = root.join("unpacked");
    fs::create_dir(&out).unwrap();
    assert!(
        Command::new("bsdtar")
            .arg("-xf")
            .arg(root.join("test.tar"))
            .arg("-C")
            .arg(&out)
            .env("LC_ALL", "C")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(fs::read_dir(&out).unwrap().count(), members.len());
    for name in members {
        assert_eq!(fs::read(out.join(name)).unwrap(), b"payload");
    }
}
