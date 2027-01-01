//! Screen veil: darkens the composed frame for the dim stage and blanks it while the output
//! is powered off.

use crate::state::State;
use wm_core::layout::Rect;

/// Darkness of a blank screen.
const BLANK_ALPHA: u8 = 255;

/// Idle veil behaviour of the compositor.
pub(crate) trait IdleVeilState {
    fn veil_active(&self) -> bool;
    /// Display-only shading over the part of each output covered by damage.
    fn veil_areas(&self, damage: Rect) -> impl Iterator<Item = (Rect, u8)>;
}

impl IdleVeilState for State {
    #[inline]
    fn veil_active(&self) -> bool {
        self.session.idle.veil.active() || !self.session.idle.outputs_off.is_empty()
    }

    fn veil_areas(&self, damage: Rect) -> impl Iterator<Item = (Rect, u8)> {
        self.outputs.iter().filter_map(move |output| {
            let alpha = if self.session.idle.outputs_off.contains(&output.id) {
                BLANK_ALPHA
            } else {
                self.session.idle.veil.alpha()
            };
            let area = output.canvas.clip(damage);

            (alpha != 0 && area.w > 0 && area.h > 0).then_some((area, alpha))
        })
    }
}

pub(crate) fn shade_rgb(pixels: &mut [u8], alpha: u8) {
    let keep = 255 - u32::from(alpha);

    for pixel in pixels.as_chunks_mut::<4>().0 {
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * keep + 127) / 255) as u8;
        }
    }
}

/// Veils 10-bit SDR codes (an XR30 plane without HDR); HDR codes take `shade_pq`.
pub(crate) fn shade_xr30(pixels: &mut [u32], alpha: u8) {
    let keep = 255 - u32::from(alpha);

    for pixel in pixels {
        let dim = |shift: u32| (((*pixel >> shift) & 1023) * keep + 127) / 255;
        *pixel = dim(20) << 20 | dim(10) << 10 | dim(0);
    }
}
