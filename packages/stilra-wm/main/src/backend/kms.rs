pub(crate) mod console;
mod crtc_color;
mod cursor;
pub(crate) mod devices;
mod diagnostics;
pub(crate) mod dispatch;
mod draw;
pub(crate) mod fake_clock;
mod flip;
pub(crate) mod frame_trace;
mod handoff;
pub(crate) mod hdr_auto;
mod hdr_metadata;
pub(crate) mod hdr_switch;
mod head;
mod hotplug;
mod monitors;
mod pacing;
mod pause;
mod power;
mod prepared;
pub(crate) mod resume;
pub(crate) use wm_kms::plan;
mod routed;
pub(crate) mod scanout;
pub(crate) mod seat;
mod session;
mod start;
pub(crate) mod startup;
mod target;
mod timing;
mod vblank;
pub use plan::{Options, Plan};
pub use session::Session;
pub(crate) use start::{Start, dry_run};
#[cfg(feature = "unit-tests")]
pub(crate) use timing::tests::{cursor_state, present};

pub(crate) use target::Pixels;
pub(crate) use wm_scanout_model::dumb_gauge::{DUMB_BYTES, DUMB_PAINTED_BYTES};

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub(crate) fn is_evdev_token(token: u64) -> bool {
    (hotplug::INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}
