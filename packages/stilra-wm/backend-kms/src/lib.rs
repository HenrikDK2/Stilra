//! The KMS side of one display: atomic commits, the cursor plane, pacing, vblank
//! callbacks and the frame the compositor draws for it. The display session and the
//! event loop above it drive the `Head`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
use wm_state::State;

pub mod crtc_color;
pub mod cursor;
pub mod devices;
mod diagnostics;
pub mod draw;
pub mod flip;
pub mod frame_trace;
mod hdr_metadata;
pub mod head;
pub mod left;
pub mod monitors;
pub mod pacing;
pub mod power;
pub mod prepared;
pub mod routed;
pub mod scanout;
pub mod timing;
pub mod vblank;

/// Sends the client events batched so far.
pub fn flush_client_events(
    state: &mut State,
    display: &mut wayland_server::Display<State>,
) -> std::io::Result<()> {
    #[cfg(feature = "input-trace")]
    state.trace.before_client_flush();
    state.pointer.frame_queued.set(false);
    let _flush = stilra_trace::profile::span!("wayland-flush");
    display.flush_clients()
}
