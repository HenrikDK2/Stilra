pub(crate) mod console;
pub(crate) use wm_backend_kms::devices;
pub(crate) mod dispatch;
pub(crate) mod fake_clock;
pub(crate) mod handoff;
pub(crate) mod hdr_auto;
pub(crate) mod hdr_switch;
pub(crate) mod hotplug;
mod monitors;
pub(crate) mod pause;
pub(crate) mod resume;
use wm_backend_kms::{cursor, draw, head, pacing, power, prepared, timing, vblank};
pub(crate) use wm_backend_kms::{frame_trace, scanout};
pub(crate) use wm_kms::plan;
pub(crate) mod seat;
pub(crate) mod session;
pub(crate) mod start;
pub(crate) mod startup;
mod target;
pub use plan::{Options, Plan};
pub use session::Session;
pub(crate) use start::{Start, dry_run};

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub fn is_evdev_token(token: u64) -> bool {
    (hotplug::INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}
#[cfg(feature = "unit-tests")]
pub(crate) use crate::testing::cursor::cursor_state;
