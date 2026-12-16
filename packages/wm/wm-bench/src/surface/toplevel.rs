//! Toplevel configure handling: requested size and `suspended` reports.
use super::Surface;
use crate::MAX_DIMENSION;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::xdg::shell::client::xdg_toplevel;

pub(super) fn configure(top: &xdg_toplevel::XdgToplevel, option: Option<&str>) {
    // Give fillers a dock group even in stress runs without installed apps.
    if option == Some("stress") {
        top.set_app_id("wm-bench".into());
    }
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

        let suspended = states
            .as_chunks::<4>()
            .0
            .iter()
            .any(|word| u32::from_ne_bytes(*word) == xdg_toplevel::State::Suspended as u32);

        if suspended != state.suspended {
            state.suspended = suspended;
            println!("suspended {}", u8::from(suspended));
        }
    }
}
