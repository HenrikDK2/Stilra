//! Display-only decorations a capture must not show. While a capture reads the
//! frame, the veil is not painted into the SDR canvas: after the copy, DISPLAY
//! (HDR) or a blended fill (SDR) darkens the shown frame, as the CPU path's
//! display-only shading does. Those pixels persist in the target, so every
//! frame repaints the whole output and the copy never sees a stale veil.
use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::veil::IdleVeilState as _;
use crate::state::State;
use stilra_sys_vulkan::vk::Area;

/// Whether the veil is drawn after the capture copy instead of into the canvas.
pub(super) fn veil_after_capture(state: &State) -> bool {
    state.capture.reads_frame() && state.veil_active()
}

/// Before drawing: a frame with a veil drawn after the copy repaints everything.
/// No damage means no frame, so the shown pixels stay as they are.
pub(super) fn damage(state: &mut State) {
    if veil_after_capture(state) && !state.dirty.is_empty() {
        state.dirty.add(state.drawn_area());
    }
}

/// The SDR target's veil after the copy: black at the veil's alpha over each area.
pub(super) fn sdr_shade(state: &State) -> Vec<(Area, [f32; 4])> {
    if !veil_after_capture(state) {
        return Vec::new();
    }

    let damage = state.dirty.iter().map(|rect| rect.clip(state.drawn_area()));

    damage
        .flat_map(move |rect| state.veil_areas(rect))
        .map(|(rect, alpha)| {
            (
                super::scene::area(rect),
                [0., 0., 0., f32::from(alpha) / 255.],
            )
        })
        .collect()
}
