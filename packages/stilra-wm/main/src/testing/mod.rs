//! In-process compositor control for tests (feature `testing`, never in product builds).
//!
//! One test process holds the compositor `State` on a headless output (Vulkan, which is
//! lavapipe without a GPU), its Wayland display, and test clients connected over socket
//! pairs. Run one case per process (nextest): the virtual clock page and Vulkan device are
//! per process.
//!
//! # Interface
//! [`Control`] (from `stilra-wm-control`, shared with the journey harness's out-of-process
//! client) is the whole surface a case uses; [`Fixture`] is its in-process implementation
//! and also implements [`Compositor`], which the `journey-wm` host serves over a socket.
//! Every query reads compositor state directly (no IPC, no `/proc` scan) and answers in
//! microseconds. Input enters through the device path real
//! hardware uses: evdev records decoded by the compositor's own decoders.
//!
//! # Time
//! The fixture freezes the process's virtual clock: real time never moves it, only
//! [`Control::advance`]. An advance re-arms every timer synchronously, then serves wakeups
//! until the compositor is idle (no ready descriptors, due timers, SHM copies, issue
//! reports or GPU draws pending) and every client has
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
#[cfg(feature = "unit-tests")]
mod client;
mod compositor;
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
use wm_testkit::clock;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_testkit::wayland;
mod xwayland;

pub use stilra_wm_control::{Codes, Frame, LayerInfo, Options};

pub use fixture::{ClientId, Fixture};
pub(crate) use hdr::frames_cursor;
pub use pass::PassHarness;
pub use wm_testkit::client::{Client, Window, WindowId};
pub(crate) use xwayland::glamor_stub;
pub use xwayland::{Sprite, XDisplay, XWindow};

pub use stilra_wm_control::{AnimationState, Compositor, Control, Input, WindowInfo};

/// Links this library into the `unit` test binary, whose tests register themselves.
#[cfg(feature = "unit-tests")]
pub fn link_unit_tests() {}
