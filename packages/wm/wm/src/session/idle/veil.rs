//! Screen veil: darkens the composed frame for the dim stage and blanks it while the output
//! is powered off.

use crate::{render::output_color::OutputColor, state::State};
use wm_core::layout::Rect;

/// Darkness of the dim stage out of 255.
const DIM_ALPHA: u8 = 160;

/// Darkness the dim stage fades to: `DIM_ALPHA`, or the number in the file named by the
/// fixture variable `WM_TEST_DIM_ALPHA`, so journeys can hold the veil at any level.
pub(super) fn dim_alpha() -> u8 {
    stilra_os::fixture_var("WM_TEST_DIM_ALPHA")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(DIM_ALPHA)
}

/// Darkness of a blank screen.
pub(super) const BLANK_ALPHA: u8 = 255;

/// Duration of the dim fade at normal speed.
pub(super) const DIM_FADE_NS: u64 = 600_000_000;

/// A darkness change running on the frame clock.
#[derive(Clone, Copy)]
struct Fade {
    from: u8,
    start_ns: u64,
    duration_ns: u64,
}

#[derive(Default)]
pub(crate) struct Veil {
    /// Darkness shown now, 0 (clear) to 255 (black).
    alpha: u8,
    target: u8,
    fade: Option<Fade>,
}

impl Veil {
    /// The veil covers pixels now or is about to; compose paths that cannot darken must step aside.
    pub(crate) fn active(&self) -> bool {
        self.alpha > 0 || self.target > 0
    }

    /// A fade is running and needs the frame clock.
    pub(crate) fn fading(&self) -> bool {
        self.fade.is_some()
    }

    /// Jumps to `alpha`; returns whether the shown darkness changed.
    pub(super) fn set(&mut self, alpha: u8) -> bool {
        self.fade = None;
        self.target = alpha;

        std::mem::replace(&mut self.alpha, alpha) != alpha
    }

    /// Starts a fade to `alpha` at frame time `now`.
    pub(super) fn fade_to(&mut self, alpha: u8, now: u64, duration_ns: u64) {
        self.target = alpha;

        if duration_ns == 0 {
            self.set(alpha);
            return;
        }

        self.fade = Some(Fade {
            from: self.alpha,
            start_ns: now,
            duration_ns,
        });
    }

    /// Moves a running fade to the frame time `now`; returns whether the darkness changed.
    pub(super) fn advance(&mut self, now: u64) -> bool {
        let Some(fade) = self.fade else {
            return false;
        };

        let progress = now.saturating_sub(fade.start_ns) as f32 / fade.duration_ns as f32;

        if progress >= 1. {
            return self.set(self.target);
        }

        let from = f32::from(fade.from);
        let mixed = from + (f32::from(self.target) - from) * progress;
        let shown = mixed.round() as u8;

        std::mem::replace(&mut self.alpha, shown) != shown
    }
}

impl State {
    pub(crate) fn veil_active(&self) -> bool {
        self.idle.veil.active() || !self.idle.outputs_off.is_empty()
    }

    /// Display-only shading over the part of each output covered by damage.
    pub(crate) fn veil_areas(&self, damage: Rect) -> impl Iterator<Item = (Rect, u8)> {
        self.outputs.iter().filter_map(move |output| {
            let alpha = if self.idle.outputs_off.contains(&output.id) {
                BLANK_ALPHA
            } else {
                self.idle.veil.alpha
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

/// Veils HDR output `codes` the way SDR mode veils: shades the composed SDR pixels `frame`
/// (XRGB8888 bytes, one per code) in signal space, then encodes them as frame pixels are.
/// While a veil shows, every HDR surface paints from its SDR shadow, so `frame` holds the
/// whole picture.
pub(crate) fn shade_pq(codes: &mut [u32], frame: &[u8], alpha: u8, output: &OutputColor) {
    const SPAN: usize = 64;
    let keep = 255 - u32::from(alpha);
    let dim = |channel: u8| (u32::from(channel) * keep + 127) / 255;
    let mut shaded = [0u32; SPAN];

    for (codes, frame) in codes.chunks_mut(SPAN).zip(frame.chunks(SPAN * 4)) {
        let shaded = &mut shaded[..codes.len()];

        for (word, &[blue, green, red, _]) in shaded.iter_mut().zip(frame.as_chunks::<4>().0) {
            *word = dim(red) << 16 | dim(green) << 8 | dim(blue);
        }

        output.encode(shaded, codes);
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
