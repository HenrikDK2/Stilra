//! Toplevel configure handling: requested size and `activate-frames` tracking.
use super::Surface;
use crate::{MAX_DIMENSION, surface_mode::Mode};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::xdg::shell::client::xdg_toplevel;

pub(super) fn configure(top: &xdg_toplevel::XdgToplevel, option: Option<&str>) {
    match option {
        // Give fillers a dock group even in stress runs without installed apps.
        Some("stress") => top.set_app_id("wm-bench".into()),
        Some("fullscreen") => top.set_fullscreen(None),
        _ => {}
    }
}

/// State `activate-frames` keeps between toplevel configures and frame callbacks.
#[derive(Default)]
pub(super) struct Activation {
    /// `activated` flag of the latest toplevel configure.
    pub(super) active: bool,
    /// `suspended` flag of the latest toplevel configure; changes print `suspended 0|1`.
    pub(super) suspended: bool,
    /// The activated state changed; the next surface configure redraws.
    pub(super) redraw_pending: bool,
    /// Redraw commits whose frame callback has not arrived yet.
    pub(super) callbacks: u32,
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let xdg_toplevel::Event::Configure {
            width,
            height,
            states,
        } = event
        else {
            return;
        };

        let scale = state.buffer_scale;
        let (width, height) = (width.saturating_mul(scale), height.saturating_mul(scale));

        if (1..=MAX_DIMENSION).contains(&width) && (1..=MAX_DIMENSION).contains(&height) {
            state.pending_size = Some((width, height));
        }

        let activated = states
            .as_chunks::<4>()
            .0
            .iter()
            .any(|word| u32::from_ne_bytes(*word) == xdg_toplevel::State::Activated as u32);

        if state.mode == Mode::ActivateFrames && activated != state.activation.active {
            state.activation.redraw_pending = true;
        }

        state.activation.active = activated;

        let suspended = states
            .as_chunks::<4>()
            .0
            .iter()
            .any(|word| u32::from_ne_bytes(*word) == xdg_toplevel::State::Suspended as u32);

        if suspended != state.activation.suspended {
            state.activation.suspended = suspended;
            println!("suspended {}", u8::from(suspended));
        }
    }
}
