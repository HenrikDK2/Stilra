use wm_compose::mirror_paint as buffer;
use wm_kms_scanout::blobs;
pub(crate) mod console;
mod crtc_color;
mod cursor;
pub(crate) mod devices;
mod diagnostics;
mod dispatch;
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
use wm_input::key_state;
mod monitors;
mod pacing;
mod pause;
mod power;
mod prepared;
use wm_scanout_model::color_restore as restore;
pub(crate) mod resume;
pub(crate) use wm_kms::plan;
use wm_kms_api::phase;
mod routed;
pub(crate) mod scanout;
mod seat;
mod session;
mod start;
pub(crate) mod startup;
mod target;
mod timing;
mod vblank;
use buffer::Buffer;
use head::Head;
use hotplug::INPUT_TOKEN_BASE;
use phase::Phase;
use plan::Result;
pub use plan::{Options, Plan};
pub use session::Session;
use routed::Routed;
use seat::Seat;
pub(crate) use start::{Start, dry_run};
#[cfg(feature = "unit-tests")]
pub(crate) use timing::tests::cursor_state;
#[cfg(feature = "unit-tests")]
pub(crate) use timing::tests::present;
use wm_scanout_model::damage_clips;
use wm_scanout_model::flip_mode::FlipMode;

pub(crate) use target::Pixels;
pub(crate) use wm_scanout_model::dumb_gauge::{DUMB_BYTES, DUMB_PAINTED_BYTES};

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub(crate) fn is_evdev_token(token: u64) -> bool {
    (INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}
