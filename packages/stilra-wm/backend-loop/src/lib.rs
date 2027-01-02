//! The KMS session of one console: its seat's input devices, and how the event loop pauses,
//! resumes and follows the display. What only the compositor root can do arrives statically
//! through [`SeatHost`].

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod console;
pub mod dispatch;
pub mod fake_clock;
pub mod headless;
pub mod host;
pub mod hotplug;
pub mod pause;
pub mod resume;
pub mod seat;
pub mod session;
pub mod time_scale;

pub use host::SeatHost;
pub use seat::Seat;
pub use session::Session;
