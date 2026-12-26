use super::super::FileType;
use super::*;
use std::os::fd::AsFd;
use std::{fs, os::unix::fs::PermissionsExt};
use stilra_os_files::file_tree::Stage;

fn fixture(stage: &Stage, name: &str, script: &str) -> PathBuf {
    let path = stage.path().join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

#[test]
fn native_picker_wins_and_cancel_does_not_launch_another_dialog() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".viewer-picker-").unwrap();
    let native = fixture(&stage, "native", r#"test "$1" = --picker-v1 || exit 2"#);
    let fallback = fixture(&stage, "fallback", "exit 3");
    let request = PickerRequest::files("/", vec![]);
    let picker = request.files_or_zenity(Some(&native), &fallback).unwrap();
    assert_eq!(picker.wait().unwrap(), PickerOutcome::Cancelled);
    let broken = fixture(&stage, "broken", "exit 1");
    assert!(
        request
            .files_or_zenity(Some(&broken), &fallback)
            .unwrap()
            .wait()
            .is_err()
    );
}

#[test]
fn fallback_preserves_filename_bytes_and_passes_the_folder_in_one_argument() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".viewer-picker-").unwrap();
    let picker = fixture(
        &stage,
        "fallback",
        r#"
        test "$1" = --file-selection || exit 2
        test "$2" = '--filename=/a folder/$PATH;*/' || exit 3
        printf '/a folder/\377one\ntwo \n\n'
    "#,
    );
    let request = PickerRequest::files("/a folder/$PATH;*", vec![FileType::new("PNG", ["png"])]);
    let expected = PathBuf::from(OsString::from_vec(b"/a folder/\xffone\ntwo \n".to_vec()));
    let pending = request.files_or_zenity(None, &picker).unwrap();
    assert_eq!(
        pending.wait().unwrap(),
        PickerOutcome::Selected(vec![expected])
    );
}

#[test]
fn only_explicit_cancellation_is_silent_and_multi_selection_cannot_fall_back() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".viewer-picker-").unwrap();
    let request = PickerRequest::files("/", vec![]);
    let cancel = fixture(&stage, "cancel", "exit 1");
    assert_eq!(
        request
            .files_or_zenity(None, &cancel)
            .unwrap()
            .wait()
            .unwrap(),
        PickerOutcome::Cancelled
    );
    for command in [
        "exit 2",
        "printf /missing_newline",
        "echo relative",
        r"printf '/a\000/b\n'",
    ] {
        let invalid = fixture(&stage, "invalid", command);
        assert!(
            request
                .files_or_zenity(None, &invalid)
                .unwrap()
                .wait()
                .is_err()
        );
    }
    assert!(request.multiple().files_or_zenity(None, &cancel).is_err());
}

#[test]
fn async_read_and_drop_use_the_same_owned_child_as_native_selection() {
    use std::time::Duration;
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".viewer-picker-").unwrap();
    let request = PickerRequest::files("/", vec![]);
    let ready = fixture(&stage, "ready", "echo /photo.png");
    let mut picker = request.files_or_zenity(None, &ready).unwrap();
    assert!(stilra_sys::event::wait_readable(picker.as_fd(), Duration::from_secs(5)).unwrap());
    let outcome = loop {
        if let Some(outcome) = picker.read_ready().unwrap() {
            break outcome;
        }
        assert!(stilra_sys::event::wait_readable(picker.as_fd(), Duration::from_secs(5)).unwrap());
    };
    assert_eq!(outcome, PickerOutcome::Selected(vec!["/photo.png".into()]));
    let blocked = fixture(&stage, "blocked", "exec sleep 20");
    let mut pending = request.files_or_zenity(None, &blocked).unwrap();
    let pid = pending.child.as_ref().unwrap().id();
    assert!(pending.read_ready().unwrap().is_none());
    drop(pending);
    assert!(!Path::new(&format!("/proc/{pid}")).exists());
}
