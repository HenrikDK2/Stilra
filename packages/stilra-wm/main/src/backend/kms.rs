pub(crate) use wm_backend_kms::devices;
pub(crate) use wm_backend_loop::console;
pub(crate) use wm_backend_loop::dispatch;
mod dry_run;
pub(crate) mod fake_clock;
pub(crate) mod hdr_auto;
pub(crate) mod hdr_switch;
mod hotplug;
mod pause;
pub(crate) mod resume;
pub(crate) use wm_backend_kms::frame_trace;
#[cfg(feature = "unit-tests")]
use wm_backend_kms::vblank;
#[cfg(feature = "unit-tests")]
use wm_backend_kms::{pacing, timing};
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
#[cfg(feature = "unit-tests")]
pub(crate) use wm_backend_loop::seat;
pub(crate) use wm_kms::plan;
mod session;
pub(crate) use dry_run::dry_run;
pub use plan::{Options, Plan};
pub use session::Session;
pub(crate) use session::SessionLink;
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
