//! Refresh arithmetic of DRM modes.

use stilra_sys_display::drm::Mode;

/// A mode with every timing the refresh rate needs.
#[inline]
pub fn valid_mode(mode: &Mode) -> bool {
    mode.hdisplay > 0 && mode.vdisplay > 0 && mode.clock > 0 && mode.htotal > 0 && mode.vtotal > 0
}

/// Refresh rate in hertz; 0 for an invalid mode.
#[inline]
pub fn hz(mode: &Mode) -> f64 {
    if !valid_mode(mode) {
        return 0.0;
    }

    f64::from(mode.clock) * 1000.0 / f64::from(mode.htotal) / f64::from(mode.vtotal)
        * if mode.flags & 16 != 0 { 2.0 } else { 1.0 }
        / if mode.flags & 32 != 0 { 2.0 } else { 1.0 }
        / f64::from(mode.vscan.max(1))
}
