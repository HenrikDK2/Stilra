pub(crate) mod console;
pub(crate) use wm_backend_kms::devices;
pub(crate) mod dispatch;
pub(crate) mod fake_clock;
mod handoff;
pub(crate) mod hdr_auto;
pub(crate) mod hdr_switch;
mod hotplug;
mod monitors;
mod pause;
pub(crate) mod resume;
use wm_backend_kms::{cursor, draw, head, pacing, power, prepared, timing, vblank};
pub(crate) use wm_backend_kms::{frame_trace, scanout};
#[cfg(feature = "unit-tests")]
mod tests {
    mod draw;
    mod pacing;
    mod retirement;
    mod session;
    pub(super) mod timing;
    mod timing_early;
    mod timing_lock;
    mod vblank;
}
pub(crate) use wm_kms::plan;
pub(crate) mod seat;
mod session;
mod start;
pub(crate) mod startup;
mod target;
pub use plan::{Options, Plan};
pub use session::Session;
pub(crate) use start::{Start, dry_run};
#[cfg(feature = "unit-tests")]
pub(crate) use tests::timing::{cursor_state, present};

#[cfg(feature = "unit-tests")]
pub(crate) use target::Pixels;

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub(crate) fn is_evdev_token(token: u64) -> bool {
    (hotplug::INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}
