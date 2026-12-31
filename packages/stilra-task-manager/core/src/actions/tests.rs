#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::stat_identity;
use std::fs;
use std::{os::unix::process::ExitStatusExt, process::Command};
use stilra_sys::peercred::effective_uid;
use stilra_test::{HANG_TIMEOUT, KillOnDrop, Watchdog};

fn child() -> (KillOnDrop, Key) {
    let child = KillOnDrop::spawn(Command::new("sleep").arg("30")).unwrap();
    let stat = fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
    let (key, _, _) = stat_identity(&stat).unwrap();
    assert_eq!(key.pid, child.id());
    (child, key)
}

#[test]
fn own_task_manager_and_session_infrastructure_stay_protected() {
    let uid = effective_uid();
    let key = Key {
        pid: std::process::id() + 1,
        start_ticks: 1,
    };
    assert!(!protected(key, uid, "editor"));
    for pid in [0, 1, std::process::id()] {
        assert!(protected(Key { pid, ..key }, uid, "editor"));
    }
    for name in [
        "stilra-wm",
        ".stilra-wm-wrap",
        "stilra-lock",
        "stilra-panel",
        ".stilra-panel-w",
        "stilra-portal",
        ".stilra-session",
        "systemd",
        "dbus-broker",
    ] {
        assert!(protected(key, uid, name), "{name}");
    }
    assert!(protected(key, uid.wrapping_add(1), "editor"));
}

#[test]
fn stale_selection_cannot_signal_or_renice_a_reused_pid() {
    let (mut child, key) = child();
    let stale = Key {
        start_ticks: key.start_ticks + 1,
        ..key
    };
    for action in [Action::ForceEnd, Action::Priority(19)] {
        assert_eq!(
            apply(stale, action).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
    assert!(child.try_wait().unwrap().is_none());
}

#[test]
fn nice_value_is_applied_and_kernel_denials_are_reported() {
    let (_child, key) = child();
    let nice = || {
        let stat = fs::read_to_string(format!("/proc/{}/stat", key.pid)).unwrap();
        stat.rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .nth(16)
            .unwrap()
            .parse::<i32>()
            .unwrap()
    };
    for invalid in [-21, 20] {
        assert_eq!(
            apply(key, Action::Priority(invalid)).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
    apply(key, Action::Priority(19)).unwrap();
    assert_eq!(nice(), 19);
    match apply(key, Action::Priority(-20)) {
        Ok(()) => assert_eq!(nice(), -20),
        Err(error) => {
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(nice(), 19);
        }
    }
}

#[test]
fn a_target_exiting_after_priority_changes_is_unconfirmed() {
    let (mut child, key) = child();
    let error = apply_with(key, effective_uid(), Action::Priority(19), |pid, nice| {
        set_thread_nice(pid, nice)?;
        child.kill()?;
        child.wait()?;
        Ok(())
    })
    .unwrap_err();

    assert!(matches!(error, Failure::Unconfirmed));
}

#[test]
fn suspend_resume_and_force_end_reach_the_selected_child() {
    let _guard = Watchdog::start("child state transitions", HANG_TIMEOUT);
    let (mut child, key) = child();
    let handle = PeerProcess::from_pid(key.pid).unwrap();
    apply(key, Action::Suspend).unwrap();
    handle.wait_stopped().unwrap();
    apply(key, Action::Resume).unwrap();
    let stat = fs::read_to_string(format!("/proc/{}/stat", key.pid)).unwrap();
    assert_ne!(stat_identity(&stat).unwrap().2, 'T');
    apply(key, Action::ForceEnd).unwrap();
    assert_eq!(child.wait().unwrap().signal(), Some(9));
}

#[test]
fn graceful_end_delivers_term_even_while_suspended() {
    let _guard = Watchdog::start("end stopped child", HANG_TIMEOUT);
    let (mut child, key) = child();
    let handle = PeerProcess::from_pid(key.pid).unwrap();
    apply(key, Action::Suspend).unwrap();
    handle.wait_stopped().unwrap();
    apply(key, Action::End).unwrap();
    assert_eq!(child.wait().unwrap().signal(), Some(15));
}

#[test]
fn ending_one_child_leaves_a_sibling_available_for_a_separate_action() {
    let _guard = Watchdog::start("independent targets", HANG_TIMEOUT);
    let (mut first, first_key) = child();
    let (mut second, second_key) = child();
    apply(first_key, Action::End).unwrap();
    assert_eq!(first.wait().unwrap().signal(), Some(15));
    assert!(second.try_wait().unwrap().is_none());
    apply(second_key, Action::ForceEnd).unwrap();
    assert_eq!(second.wait().unwrap().signal(), Some(9));
}

#[test]
fn reserved_pids_and_invalid_nice_fail_before_set_nice() {
    let mut invoked = false;
    for pid in [0, 1, std::process::id()] {
        let key = Key {
            pid,
            start_ticks: 1,
        };
        let err = apply_with(key, effective_uid(), Action::Priority(0), |_, _| {
            invoked = true;
            Ok(())
        })
        .unwrap_err();
        assert!(matches!(
            err,
            Failure::Other(ref e) if e.kind() == io::ErrorKind::PermissionDenied
        ));
    }

    for bad_nice in [-21, 20, i32::MIN, i32::MAX] {
        let key = Key {
            pid: u32::MAX - 1,
            start_ticks: 1,
        };
        let err = apply_with(key, effective_uid(), Action::Priority(bad_nice), |_, _| {
            invoked = true;
            Ok(())
        })
        .unwrap_err();
        assert!(matches!(
            err,
            Failure::Other(ref e) if e.kind() == io::ErrorKind::InvalidInput
        ));
    }

    assert!(!invoked);
}

#[test]
fn exited_target_never_invokes_set_nice() {
    let (mut child, key) = child();
    child.kill().unwrap();
    child.wait().unwrap();

    let mut invoked = false;
    let err = apply_with(key, effective_uid(), Action::Priority(10), |_, _| {
        invoked = true;
        Ok(())
    })
    .unwrap_err();
    assert!(!invoked);
    assert!(matches!(
        err,
        Failure::Other(ref e) if e.kind() == io::ErrorKind::NotFound
    ));
}

#[test]
fn target_exiting_between_check_and_liveness_guard_never_invokes_set_nice() {
    let (mut child, key) = child();
    let mut invoked = false;
    let err = apply_with_hook(
        key,
        effective_uid(),
        Action::Priority(10),
        || {
            child.kill().unwrap();
            child.wait().unwrap();
        },
        |_, _| {
            invoked = true;
            Ok(())
        },
    )
    .unwrap_err();
    assert!(!invoked);
    assert!(matches!(
        err,
        Failure::Other(ref e) if e.kind() == io::ErrorKind::NotFound
    ));
}
