//! The session lock's state: who holds it, what reached the screen and the surfaces made
//! for it. The requests and the scene stay in the compositor.
use crate::recovery::Recovery;
use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_surface_v1 as lock_surface, ext_session_lock_v1 as lock,
};
use wayland_server::Resource;
use wm_core_api::layout::Rect;
use wm_output::outputs::Output;

/// Whether the session is locked, and which client holds the lock.
#[derive(Default)]
pub struct SessionLock {
    /// Content is hidden and input restricted.
    locked: bool,
    /// Lock object of the live lock client; `None` after a crash.
    owner: Option<lock::ExtSessionLockV1>,
    recovery: Option<Recovery>,
    /// Replacements started since the last mapped one (or unlock).
    pub attempts: u8,
    /// Mapped replacements in a row that died within seconds.
    pub quick: u8,
    pub started: Option<u64>,
    pub presentation: Presentation,
    #[cfg(feature = "testing")]
    pub fixture: Option<std::process::Command>,
}

impl SessionLock {
    #[cfg(feature = "unit-tests")]
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Hides content and restricts input; only [`Self::release`] undoes it.
    #[inline]
    pub fn engage(&mut self) {
        self.locked = true;
    }

    /// The desktop may show again. The caller has checked who asked.
    #[inline]
    pub fn release(&mut self) {
        self.locked = false;
    }

    #[inline]
    pub fn set_owner(&mut self, owner: lock::ExtSessionLockV1) {
        self.owner = Some(owner);
    }

    /// The lock client is gone; the session stays as it is.
    #[inline]
    pub fn clear_owner(&mut self) {
        self.owner = None;
    }

    #[inline]
    pub fn has_owner(&self) -> bool {
        self.owner.is_some()
    }

    #[inline]
    pub fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }

    #[inline]
    pub fn recovery_mut(&mut self) -> Option<&mut Recovery> {
        self.recovery.as_mut()
    }

    #[inline]
    pub fn set_recovery(&mut self, recovery: Recovery) {
        self.recovery = Some(recovery);
    }

    #[inline]
    pub fn clear_recovery(&mut self) {
        self.recovery = None;
    }

    /// Whether the session is locked, with or without a live lock client.
    #[inline]
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Only private recovery takes over the watcher's child retry and
    /// suspend delay. Public owners cannot vouch for a drawn lock screen.
    #[inline]
    pub fn watcher_managed(&self) -> bool {
        self.locked && self.recovery.is_some()
    }

    #[inline]
    pub fn owns(&self, object: &lock::ExtSessionLockV1) -> bool {
        self.owner.as_ref() == Some(object)
    }
}

/// Progress of the locked scene towards the display.
#[derive(Default)]
pub struct Presentation {
    /// The first frame composed with the locked scene, per output that waits for it.
    pub frames: Vec<(u32, u64)>,
    /// Outputs that showed it.
    pub seen: Vec<u32>,
    /// A frame of the locked scene reached every output.
    pub shown: bool,
    /// Owner waiting for `locked`.
    pub waiting: Option<lock::ExtSessionLockV1>,
}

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

    #[inline]
    pub fn output<'a>(&self, session: &SessionLock, outputs: &'a [Output]) -> Option<&'a Output> {
        if !self.role.is_alive() || !session.owns(&self.owner) {
            return None;
        }

        let id = self.output?;
        outputs.iter().find(|output| output.id == id)
    }

    #[inline]
    pub fn arrange(
        &mut self,
        session: &SessionLock,
        outputs: &[Output],
        serial: &mut u32,
    ) -> Option<Rect> {
        let Some(output) = self.output(session, outputs) else {
            self.output = None;
            return None;
        };

        self.configure(output.logical_size(), serial);

        Some(output.canvas)
    }

    fn configure(&mut self, size: (i32, i32), serial: &mut u32) {
        if self.configured == Some(size) {
            return;
        }

        *serial = serial.wrapping_add(1);
        self.role.configure(*serial, size.0 as u32, size.1 as u32);
        self.configured = Some(size);
    }
}
