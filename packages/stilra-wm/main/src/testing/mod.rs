//! In-process compositor control for tests (feature `testing`, never in product builds).
//!
//! One test process holds the compositor `State` on a headless output (Vulkan, which is
//! lavapipe without a GPU), its Wayland display, and test clients connected over socket
//! pairs. Run one case per process (nextest): the virtual clock page and Vulkan device are
//! per process.
//!
//! # Interface
//! [`Control`] is the whole surface a case (or the journey harness) uses; [`Fixture`] is its
//! in-process implementation. Every query reads compositor state directly (no IPC, no
//! `/proc` scan) and answers in microseconds. Input enters through the device path real
//! hardware uses: evdev records decoded by the compositor's own decoders.
//!
//! # Time
//! The fixture freezes the process's virtual clock: real time never moves it, only
//! [`Control::advance`]. An advance re-arms every timer synchronously, then serves wakeups
//! until the compositor is idle (no ready descriptor, no due timer) and every client has
//! round-tripped, so the state a case reads after it is final for that virtual time.
//!
//! # Example
//! ```no_run
//! use std::time::Duration;
//! use wm::testing::{Control, Fixture, Input};
//!
//! let mut wm = Fixture::new();
//! let client = wm.add_client();
//! wm.client(client).create_window("demo", 0x20_60_c0);
//! wm.advance(Duration::from_millis(9));
//! let window = wm.window("demo");
//! assert_eq!(wm.focused(), Some(window.id));
//! wm.chord(&[125], 32); // Super+D closes the focused window.
//! wm.advance(Duration::from_millis(9));
//! assert!(wm.windows().is_empty());
//! ```

mod boot;
mod client;
mod clipboard;
mod clock;
mod device;
mod dumb;
pub(crate) mod emulated;
mod external;
mod fixture;
mod frame;
mod hdr;
mod input;
mod login;
pub mod pass;
mod release_load;
pub(crate) mod scene;
pub use release_load::ReleaseLoad;
#[cfg(feature = "unit-tests")]
pub(crate) mod peer;
mod query;
pub(crate) mod wayland;
mod xwayland;

pub use client::{Client, Window, WindowId};
pub use external::LayerInfo;
pub use fixture::{ClientId, Fixture, Options};
pub use frame::Frame;
pub use hdr::Codes;
pub(crate) use hdr::frames_cursor;
pub use pass::PassHarness;
pub(crate) use xwayland::glamor_stub;
pub use xwayland::{Sprite, XDisplay, XWindow};

use std::time::Duration;

/// Test control of a running compositor. Object safe, so a harness can hold
/// `Box<dyn Control>` and a later out-of-process implementation can share it.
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

/// A mapped toplevel as the compositor lays it out, in output pixels `[x, y, w, h]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u32,
    pub app_id: Option<String>,
    pub title: String,
    /// Tile including the border; `None` while not laid out (another workspace).
    pub rect: Option<[i32; 4]>,
    /// Client content inside the border.
    pub content: Option<[i32; 4]>,
    /// What this frame draws: the animated tile while an animation runs, else `rect`.
    pub drawn: Option<[i32; 4]>,
    /// Opacity this frame draws, in percent.
    pub opacity: u8,
    pub floating: bool,
    pub workspace: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationState {
    /// Running window animations: `(window id, kind)`, kind such as `"open"`.
    pub tracks: Vec<(u32, &'static str)>,
    /// Any animation runs: window tracks, close ghosts, fades, previews, overview.
    pub running: bool,
    /// Nothing runs and no damage waits for a frame: the presented frame is final.
    pub settled: bool,
}

/// One input event. Positions are output pixels (whole pixels reach the device).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// A key (evdev code) on the keyboard; modifiers are keys too.
    Key {
        code: u32,
        down: bool,
    },
    /// Absolute pointer motion.
    PointerTo {
        x: f64,
        y: f64,
    },
    /// A pointer button (evdev code, 272 = left).
    Button {
        code: u32,
        down: bool,
    },
    /// Wheel notches on the pointer (evdev `REL_WHEEL`: positive scrolls up).
    Wheel {
        notches: i32,
    },
    TouchDown {
        slot: u32,
        x: f64,
        y: f64,
    },
    TouchMotion {
        slot: u32,
        x: f64,
        y: f64,
    },
    TouchUp {
        slot: u32,
    },
}

/// Links this library into the `unit` test binary, whose tests register themselves.
#[cfg(feature = "unit-tests")]
pub fn link_unit_tests() {}
