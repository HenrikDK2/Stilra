pub(crate) mod console;
pub(crate) use wm_backend_kms::devices;
pub(crate) mod dispatch;
mod dry_run;
pub(crate) mod fake_clock;
pub(crate) mod hdr_auto;
pub(crate) mod hdr_switch;
mod hotplug;
mod pause;
pub(crate) mod resume;
#[cfg(feature = "unit-tests")]
use wm_backend_kms::vblank;
use wm_backend_kms::{cursor, draw, head, pacing, power, prepared, timing};
pub(crate) use wm_backend_kms::{frame_trace, scanout};
#[cfg(feature = "unit-tests")]
mod tests {
    mod dispatch_drm;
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
pub(crate) use dry_run::dry_run;
pub use plan::{Options, Plan};
pub use session::Session;
#[cfg(feature = "unit-tests")]
pub(crate) use tests::timing::{cursor_state, present};
pub(crate) use wm_backend_display::start::Start;
pub(crate) use wm_backend_display::startup;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_core::pixels::Pixels;

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub(crate) fn is_evdev_token(token: u64) -> bool {
    (hotplug::INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}
