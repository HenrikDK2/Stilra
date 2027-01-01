//! `ext_session_lock_surface_v1` role of a surface. Which output it covers and when it
//! takes the keyboard stay with the compositor.

use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_surface_v1 as lock_surface, ext_session_lock_v1 as lock,
};
use wayland_server::Resource;
use wm_core_api::layout::Rect;
use wm_output::outputs::Output;

/// A surface's permanent role and the lock and output it was created for.
pub struct LockSurface {
    pub role: lock_surface::ExtSessionLockSurfaceV1,
    pub owner: lock::ExtSessionLockV1,
    /// Cleared permanently when the output is removed.
    pub output: Option<u32>,
    pub configured: Option<(i32, i32)>,
}

impl LockSurface {
    #[inline]
    pub fn is_alive(&self) -> bool {
        self.role.is_alive()
    }

    /// Sends the size once per change.
    fn configure(&mut self, size: (i32, i32), serial: &mut u32) {
        if self.configured == Some(size) {
            return;
        }

        *serial = serial.wrapping_add(1);
        self.role.configure(*serial, size.0 as u32, size.1 as u32);
        self.configured = Some(size);
    }

    /// The output this covers; `owned` says whether its lock is the session's live one.
    pub fn output<'a>(&self, owned: bool, outputs: &'a [Output]) -> Option<&'a Output> {
        if !self.role.is_alive() || !owned {
            return None;
        }

        let id = self.output?;
        outputs.iter().find(|output| output.id == id)
    }

    /// Drops the output that went away, else configures the surface to it and returns its
    /// canvas.
    pub fn arrange(&mut self, owned: bool, outputs: &[Output], serial: &mut u32) -> Option<Rect> {
        let Some(output) = self.output(owned, outputs) else {
            self.output = None;
            return None;
        };

        self.configure(output.logical_size(), serial);

        Some(output.canvas)
    }
}
