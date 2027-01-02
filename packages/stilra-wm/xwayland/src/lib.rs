//! Xwayland: the X server process, its X11 window manager connection, clipboard bridge and
//! settings. Compositor state is reached only through [`XwmHost`].
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

mod acceleration;
mod host;
mod keys;
mod manager;
mod ready;
mod selection;
mod server;
mod state;
mod titles;

pub use acceleration::set as set_acceleration;
pub use host::{CursorImage, Launch, Managed, Placement, Reconcile, XwmHost};
pub use keys::{FocusDelivery, Keys, Mode, RoutedKey, SeatKey};
pub use manager::{WIRE, Window};
pub use selection::FIRST as TRANSFER;
pub use server::Server;
pub use state::{XState, XSurface};
pub use titles::XTitles;

/// Poll token of the X display listeners.
pub const LISTENER: u64 = 1 << 62;
/// Poll token of the `-displayfd` readiness pipe.
pub const READY: u64 = LISTENER + 1;
/// What we watch on client windows: PropertyChange, and FocusChange because child focus that
/// the client assigns can arrive late.
const WINDOW_EVENTS: u32 = (1 << 22) | (1 << 21);
