pub(crate) mod console;
pub(crate) use wm_backend_kms::devices;
pub(crate) mod dispatch;
pub(crate) mod dry_run;
pub(crate) mod fake_clock;
pub(crate) mod hdr_auto;
pub(crate) mod hdr_switch;
pub(crate) mod hotplug;
pub(crate) mod pause;
pub(crate) mod resume;
use wm_backend_kms::{cursor, draw, head, pacing, power, prepared, timing};
pub(crate) use wm_backend_kms::{frame_trace, scanout};
pub(crate) use wm_kms::plan;
pub(crate) mod seat;
pub(crate) mod session;
pub(crate) use dry_run::dry_run;
pub use plan::{Options, Plan};
pub use session::Session;
pub(crate) use wm_backend_display::start::Start;
pub(crate) use wm_backend_display::startup;

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub fn is_evdev_token(token: u64) -> bool {
    (hotplug::INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}
#[cfg(feature = "unit-tests")]
pub(crate) use crate::testing::cursor::cursor_state;
