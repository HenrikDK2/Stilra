//! Run reads how to start a file on the launch lane, not on the caller's thread.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{os::fd::AsFd, path::PathBuf, sync::Arc, time::Duration};

use files_ops::lanes::{Lanes, Reply};
use stilra_sys::inotify::DirectoryWatch;

#[test]
fn a_program_comes_back_as_a_launch() {
    let watch = Arc::new(DirectoryWatch::new(&[]).unwrap());
    let (lanes, replies) = Lanes::new(watch).unwrap();
    assert!(lanes.program(PathBuf::from("/nonexistent/Editor")));

    assert!(stilra_sys::event::wait_readable(replies.as_fd(), Duration::from_secs(5)).unwrap());
    let mut started = Vec::new();
    replies
        .drain(|reply| {
            if let Reply::Program(launch) = reply {
                started.push(launch.id().to_owned());
            }
        })
        .unwrap();

    assert_eq!(started, ["Editor"]);
}
