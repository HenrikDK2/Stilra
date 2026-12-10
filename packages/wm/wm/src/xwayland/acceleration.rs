//! Whether Xwayland runs glamor (and so DRI3) or stays on shm.
use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

use wm_core::config::XwaylandAcceleration;

static OFF: AtomicBool = AtomicBool::new(false);
/// Glamor failed to start once: later Xwayland generations stay on shm.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Applies `output { xwayland-acceleration }`; takes effect at the next Xwayland start.
pub fn set(mode: XwaylandAcceleration) {
    OFF.store(mode == XwaylandAcceleration::Off, Ordering::Relaxed);
}

/// The Xwayland binary; in-process cases may replace it with a glamor that fails to start.
pub(super) fn program() -> &'static std::path::Path {
    #[cfg(feature = "testing")]
    if let Some(stub) = crate::testing::glamor_stub() {
        return stub;
    }

    std::path::Path::new("Xwayland")
}

/// Xwayland needs the render node Wayland clients already get from linux-dmabuf feedback.
fn available() -> bool {
    #[cfg(feature = "testing")]
    if crate::testing::glamor_stub().is_some() {
        return true;
    }

    // Journeys without a render node force the glamor path to test the shm retry.
    stilra_os::fixture_var("WM_TEST_XWAYLAND_GLAMOR").is_some()
        || crate::handlers::linux_dmabuf::device_number().is_ok_and(|device| device != 0)
}

/// `-shm` turns glamor off, and DRI3 with it, so X11 GL clients fall back to software.
/// Returns whether glamor is allowed; logs the chosen path.
pub(super) fn configure(cmd: &mut Command) -> bool {
    let reason = if OFF.load(Ordering::Relaxed) {
        "xwayland-acceleration off"
    } else if FAILED.load(Ordering::Relaxed) {
        "glamor failed earlier"
    } else if !available() {
        "no render node"
    } else {
        stilra_log::info!("app", "Xwayland: glamor (DRI3)");
        return true;
    };

    stilra_log::info!("app", "Xwayland: shm only, no DRI3 ({reason})");
    cmd.arg("-shm");

    false
}

/// A glamor Xwayland died or failed readiness: true when the pending client should be served by
/// a restart on shm instead of being dropped.
pub(super) fn retry(glamor: bool) -> bool {
    if !glamor {
        return false;
    }

    FAILED.store(true, Ordering::Relaxed);
    stilra_log::warn!(
        "app",
        "Xwayland with glamor failed to start; restarting with -shm"
    );

    true
}
