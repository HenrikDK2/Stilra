//! The KMS session of one console: its seat's input devices, and how the event loop pauses,
//! resumes and follows the display. What only the compositor root can do arrives statically
//! through [`SeatHost`].

#![forbid(unsafe_code)]

pub mod host;
pub mod hotplug;
pub mod pause;
pub mod resume;
pub mod seat;
pub mod session;

pub use host::SeatHost;
pub use seat::Seat;
pub use session::Session;
