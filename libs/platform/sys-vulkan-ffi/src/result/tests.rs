#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::fs::File;
use std::io::ErrorKind;
use std::os::fd::{AsRawFd, IntoRawFd};

#[test]
fn successful_sync_fd_export_can_already_be_signaled() {
    // SAFETY: the successful export writes the already-signaled sentinel.
    let completion = unsafe {
        export_sync_file(|fd| {
            *fd = -1;
            VK_SUCCESS
        })
    };

    assert!(completion.unwrap().is_none());
}

#[test]
fn other_negative_sync_fd_outputs_are_errors() {
    // SAFETY: neither malformed response can construct an OwnedFd.
    unsafe {
        let invalid = export_sync_file(|fd| {
            *fd = -2;
            VK_SUCCESS
        });
        assert_eq!(invalid.unwrap_err().kind(), ErrorKind::Other);
        assert_eq!(
            export_sync_file(|_| VK_SUCCESS).unwrap_err().kind(),
            ErrorKind::Other
        );
    }
}

#[test]
fn a_fence_export_without_a_free_descriptor_is_tried_again_on_the_spare_one() {
    let refused = VK_ERRORS_EXHAUSTED[2];
    // As the session does at startup, hold one descriptor back.
    stilra_sys::file_limit::raise_to_hard().unwrap();
    let file = File::open("/dev/null").unwrap();
    let raw = file.as_raw_fd();
    let mut file = Some(file);
    let mut calls = 0;
    // SAFETY: on success the export transfers the fixture's owned descriptor.
    let fd = unsafe {
        export_sync_file(|fd| {
            calls += 1;
            if calls == 1 {
                return refused;
            }

            *fd = file.take().unwrap().into_raw_fd();
            VK_SUCCESS
        })
    };

    assert_eq!((fd.unwrap().unwrap().as_raw_fd(), calls), (raw, 2));

    // SAFETY: these exports fail and transfer no descriptor.
    unsafe {
        // No spare is left. The renderer may come back after such a shortage.
        let error = export_sync_file(|_| refused).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::OutOfMemory);
        let error = export_sync_file(|_| VK_ERROR_DEVICE_LOST).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::BrokenPipe);
    }
}
