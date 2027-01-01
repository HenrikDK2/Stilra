//! A confirmed Run reads how to start its file on the launch lane, and checks the file there
//! again right before starting it.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{io, os::fd::AsFd, path::PathBuf, sync::Arc, time::Duration};

use files_ops::lanes::{Lanes, Reply};
use stilra_app_runtime::Completions;
use stilra_sys::{event::wait_readable, inotify::DirectoryWatch};

fn next(replies: &Completions<Reply>) -> Reply {
    assert!(wait_readable(replies.as_fd(), Duration::from_secs(5)).unwrap());
    let mut received = None;
    replies.drain(|reply| received = Some(reply)).unwrap();
    received.unwrap()
}

#[test]
fn a_confirmed_run_starts_only_while_its_check_passes() {
    let watch = Arc::new(DirectoryWatch::new(&[]).unwrap());
    let (lanes, replies) = Lanes::new(watch).unwrap();
    let changed = || Err(io::Error::other("The file changed before it could be run"));

    for (check, expected) in [
        (None, Ok(())),
        (
            Some(changed),
            Err("The file changed before it could be run".to_owned()),
        ),
    ] {
        let check: files_ops::lanes::Check = match check {
            Some(check) => Box::new(check),
            None => Box::new(|| Ok(())),
        };
        assert!(lanes.program(PathBuf::from("/bin/sh"), check));

        let Reply::Program(launch, check) = next(&replies) else {
            panic!("expected the launch");
        };

        assert_eq!(launch.id(), "sh");

        assert!(lanes.run(*launch, check));
        let Reply::Ran(result) = next(&replies) else {
            panic!("expected the outcome");
        };

        assert_eq!(result, expected);
    }
}
