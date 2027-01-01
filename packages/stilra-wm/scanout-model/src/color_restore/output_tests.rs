//! Restoration-owner tests with injected I/O; no constructed DRM Session/Drop.
use super::{ColorRestore, output};
use std::{
    cell::{Cell, RefCell},
    io,
};

#[test]
fn failed_vrr_retains_enabled_and_always_attempts_color() {
    for color_fails in [false, true] {
        let mut enabled = true;
        let order = RefCell::new(Vec::new());
        let (vrr, color) = output(
            &mut enabled,
            || {
                order.borrow_mut().push("vrr");
                Err(io::ErrorKind::WouldBlock.into())
            },
            || {
                order.borrow_mut().push("color");
                if color_fails {
                    Err(io::ErrorKind::PermissionDenied.into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(*order.borrow(), ["vrr", "color"]);
        assert_eq!(
            vrr.expect_err("the step fails").kind(),
            io::ErrorKind::WouldBlock
        );
        if color_fails {
            assert_eq!(
                color.expect_err("the step fails").kind(),
                io::ErrorKind::PermissionDenied
            );
        } else {
            color.expect("the restore succeeds");
        }
        assert!(
            enabled,
            "a failed disable must not retire the VRR obligation"
        );
    }
}

#[test]
fn subsequent_restoration_retries_each_failed_operation_and_clears_once() {
    let mut enabled = true;
    let mut color = ColorRestore { required: true };
    let vrr_calls = Cell::new(0);
    let color_calls = Cell::new(0);
    let (vrr, first_color) = output(
        &mut enabled,
        || {
            vrr_calls.set(vrr_calls.get() + 1);
            Err(io::Error::other("VRR refused"))
        },
        || {
            color.restore(|| {
                color_calls.set(color_calls.get() + 1);
                Err(io::Error::other("color refused"))
            })
        },
    );
    assert!(vrr.is_err());
    assert!(first_color.is_err());
    let (vrr, retried_color) = output(
        &mut enabled,
        || {
            vrr_calls.set(vrr_calls.get() + 1);
            Ok(())
        },
        || {
            color.restore(|| {
                color_calls.set(color_calls.get() + 1);
                Ok(())
            })
        },
    );
    vrr.expect("the restore succeeds");
    retried_color.expect("the restore succeeds");
    assert_eq!(
        vrr_calls.get(),
        2,
        "the failed VRR write still needs a real retry"
    );
    assert_eq!(color_calls.get(), 2);
    assert!(!enabled);
    let (vrr, finished_color) = output(
        &mut enabled,
        || panic!("a successful VRR restore must not be repeated"),
        || color.restore(|| panic!("a successful color restore must not be repeated")),
    );
    vrr.expect("the restore succeeds");
    finished_color.expect("the restore succeeds");
}

#[test]
fn color_retry_does_not_repeat_a_successful_vrr_disable() {
    let mut enabled = true;
    let mut color = ColorRestore { required: true };
    let (vrr, failed_color) = output(
        &mut enabled,
        || Ok(()),
        || color.restore(|| Err(io::Error::other("color refused"))),
    );
    vrr.expect("the restore succeeds");
    assert!(failed_color.is_err());
    assert!(!enabled);
    let (vrr, retried_color) = output(
        &mut enabled,
        || panic!("VRR has already been disabled"),
        || color.restore(|| Ok(())),
    );
    vrr.expect("the restore succeeds");
    retried_color.expect("the restore succeeds");
}

#[test]
fn disabled_vrr_still_allows_color_restoration() {
    let mut enabled = false;
    let mut color = ColorRestore { required: true };
    let calls = Cell::new(0);
    let (vrr, color) = output(
        &mut enabled,
        || panic!("an inactive VRR output needs no disable"),
        || {
            color.restore(|| {
                calls.set(calls.get() + 1);
                Ok(())
            })
        },
    );
    vrr.expect("the restore succeeds");
    color.expect("the restore succeeds");
    assert_eq!(calls.get(), 1);
    assert!(!enabled);
}
