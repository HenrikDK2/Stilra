//! Whether Xwayland runs glamor (and so DRI3) or stays on shm.
use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

use wm_settings::config::XwaylandAcceleration;

static OFF: AtomicBool = AtomicBool::new(false);
/// Glamor failed to start once: later Xwayland generations stay on shm.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Applies `output { xwayland-acceleration }`; takes effect at the next Xwayland start.
pub fn set(mode: XwaylandAcceleration) {
    OFF.store(mode == XwaylandAcceleration::Off, Ordering::Relaxed);
}

/// `-shm` turns glamor off, and DRI3 with it, so X11 GL clients fall back to software.
/// `render_node`: Xwayland can get the render node Wayland clients get from linux-dmabuf
/// feedback. Returns whether glamor is allowed; logs the chosen path.
pub(super) fn configure(cmd: &mut Command, render_node: bool) -> bool {
    let reason = if OFF.load(Ordering::Relaxed) {
        "xwayland-acceleration off"
    } else if FAILED.load(Ordering::Relaxed) {
        "glamor failed earlier"
    } else if !render_node {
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
