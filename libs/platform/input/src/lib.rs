//! Input device logic without I/O: evdev records in, pointer-level events out.
//!
//! A [`Touchpad`] turns multitouch frames into motion, buttons, scrolling and
//! gestures. Settings come from [`Settings`]; [`Accel`] shapes motion.
//!
//! ```text
//! use stilra_input::{Event, Raw, Settings, Touchpad, codes::*};
//!
//! let mut pad = Touchpad::new(Settings::default(), 1000, 10, 10);
//! let mut events = Vec::new();
//! let mut feed = |time, kind, code, value| {
//!     pad.event(Raw { time_us: time, kind, code, value }, &mut |e| events.push(e));
//! };
//!
//! // One finger touches down and lifts at once: a tap.
//! feed(0, EV_ABS, ABS_MT_TRACKING_ID, 1);
//! feed(0, EV_ABS, ABS_MT_POSITION_X, 500);
//! feed(0, EV_ABS, ABS_MT_POSITION_Y, 300);
//! feed(0, EV_SYN, SYN_REPORT, 0);
//! feed(50_000, EV_ABS, ABS_MT_TRACKING_ID, -1);
//! feed(50_000, EV_SYN, SYN_REPORT, 0);
//! assert!(events.contains(&Event::Button { code: BTN_LEFT, down: true }));
//! ```

pub mod accel;
pub mod codes;
pub mod event;
pub mod keys;
mod mouse;
pub mod settings;
pub mod tablet;
mod touchpad;
pub mod touchscreen;

pub use accel::{Accel, Profile};
pub use event::{Event, Raw};
pub use mouse::{Mouse, WHEEL_PX_PER_DETENT};
pub use settings::{Scroll, ScrollMethod, Settings};
pub use touchpad::Touchpad;
pub use touchscreen::Touchscreen;
