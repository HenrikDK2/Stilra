//! Test control of a running compositor, shared by wm's in-process fixture
//! (`wm_journey::testing::Fixture`) and the journey harness, which drives the same fixture in a
//! separate `journey-wm` process over [`wire`]. App test crates link only this crate and
//! the harness, never the compositor, so a compositor edit does not rebuild them.
//!
//! [`Control`] is the case-facing surface; [`Compositor`] adds what a harness needs to
//! boot it, run apps on it and read its diagnostics. Both are implemented by the fixture
//! (in process) and by the harness's remote client.

mod codes;
mod types;
pub mod wire;

pub use codes::Codes;
pub use types::{
    AnimationState, Frame, Input, LayerInfo, LockRecovery, Options, Sample, WindowInfo,
};

use std::{
    os::{fd::BorrowedFd, unix::net::UnixStream},
    time::Duration,
};

/// Test control of a running compositor. Object safe, so a harness can hold
/// `Box<dyn Control>`.
pub trait Control {
    /// Mapped toplevels, bottom to top in stacking order.
    fn windows(&self) -> Vec<WindowInfo>;

    /// Surface id of the keyboard focus.
    fn focused(&self) -> Option<u32>;

    /// Index of the active workspace (0 is the first).
    fn workspace(&self) -> usize;

    /// Running animations and whether the presented frame is final.
    fn animation(&self) -> AnimationState;

    /// Delivers one input event through the real device path.
    fn input(&mut self, input: Input);

    /// The latest presented frame, copied from memory.
    fn frame(&mut self) -> Frame;

    /// Advances virtual time by `dt` (zero just settles) and returns once the compositor
    /// is idle and every client has round-tripped.
    fn advance(&mut self, dt: Duration);

    /// The window with `app_id`; panics when none or several are mapped.
    fn window(&self, app_id: &str) -> WindowInfo {
        let mut matching = self
            .windows()
            .into_iter()
            .filter(|window| window.app_id.as_deref() == Some(app_id));
        let window = matching
            .next()
            .unwrap_or_else(|| panic!("no window {app_id}"));
        assert!(matching.next().is_none(), "several windows {app_id}");

        window
    }

    /// Presses `modifiers` (evdev codes) in order, taps `key`, releases them in reverse.
    fn chord(&mut self, modifiers: &[u32], key: u32) {
        let keys = modifiers.iter().chain([&key]);

        for &code in keys.clone() {
            self.input(Input::Key { code, down: true });
        }

        for &code in keys.rev() {
            self.input(Input::Key { code, down: false });
        }
    }
}

/// What the journey harness needs beyond [`Control`]: boot, clients in child processes,
/// the readiness descriptor to block on while they work, and the compositor diagnostics
/// shared journey helpers read. The fixture's inherent methods of the same names take
/// precedence in method calls on it.
pub trait Compositor: Control {
    /// Boots a compositor in this process's case environment.
    fn boot(options: Options) -> Self
    where
        Self: Sized;

    /// Mapped layer surfaces, sorted by id.
    fn layers(&self) -> Vec<LayerInfo>;

    /// The compositor's process id, which keys its per-process files (wallpaper previews).
    fn pid(&self) -> u32;

    /// Readable while a compositor wakeup is ready to serve (an epoll descriptor).
    fn wakeups(&self) -> BorrowedFd<'_>;

    /// A new client served like any accepted one: the child's end of its socket pair.
    fn connect_external(&mut self) -> UnixStream;

    /// The private `wm-portal` connection: the child's end of its socket pair.
    fn connect_portal(&mut self) -> UnixStream;

    /// Whether the output signals HDR (its frames are PQ codes).
    fn signals_hdr(&self) -> bool;

    /// The latest presented frame as output codes.
    fn codes(&mut self) -> Codes;

    /// One request line on the control socket, answered by the product's handler.
    fn ctl(&mut self, line: &str) -> Result<String, String>;

    /// Re-reads the user config as a saved config reloads; returns the errors.
    fn reload_config(&mut self) -> Vec<String>;

    /// The lock client the next supervised lock recovery starts.
    fn set_lock_recovery(&mut self, recovery: LockRecovery);

    /// Starts recording compositor profile events; [`Compositor::stop_profile`] ends it.
    fn start_profile(&self);

    /// Ends the recording [`Compositor::start_profile`] began and returns its samples.
    fn stop_profile(&mut self) -> Vec<Sample>;
}
