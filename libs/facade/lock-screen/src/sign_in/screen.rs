//! Per-output greeter buffers and blurred wallpaper.

use super::{Painting, View};
use crate::wallpaper::Wallpaper;
use crate::{motion::Levels, stage};
use std::ops::Range;
use stilra_app::{OutputMemory, Size, wl::Scale};
use stilra_image::BackdropBlur;
use stilra_ui::{Rect, Rgba};

/// Keep one paint band rather than another full-sized image beside Wayland's buffers.
const BAND_ROWS: i32 = 64;

/// Logical dimensions and integer buffer scale of a sign-in surface.
///
/// ```
/// use stilra_app::{Size, wl::Scale};
/// use stilra_lock_screen::sign_in::Surface;
/// let surface = Surface { size: Size::new(960, 540), scale: Scale::from_integer(2) };
/// ```
pub struct Surface {
    pub size: Size,
    pub scale: Scale,
}

/// Per-output sign-in canvas and wallpaper cache.
///
/// ```ignore
/// screen.draw(surface, memory, &mut painting, &view, (revision, wallpaper, Some("DP-1")));
/// ```
#[derive(Default)]
pub struct Screen {
    key: (Size, u64),
    background: Option<Background>,
    pixels: Vec<u32>,
    account_position: Option<f32>,
    levels: Levels,
    scratch: Vec<u32>,
    /// Gradient rows kept for the wallpaper's crossfade.
    gradient: Vec<u32>,
    /// Share of the gradient still showing through, and whether it changed since the last paint.
    fade: (f32, bool),
}

enum Background {
    Gradient(Vec<u32>),
    Wallpaper(Vec<u32>),
}

impl Screen {
    /// Entrance or exit progress for the next paint; settled by default.
    pub fn set_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }

    /// How far the wallpaper has replaced the gradient: 0 gradient, 1 wallpaper (the default).
    pub fn set_backdrop_mix(&mut self, amount: f32) {
        let gradient = 1.0 - amount.clamp(0.0, 1.0);
        self.fade = (gradient, self.fade.1 || gradient != self.fade.0);
    }

    /// Account row position in the last frame sent to this output.
    pub fn account_position(&self) -> Option<f32> {
        self.account_position
    }

    pub fn draw(
        &mut self,
        surface: Surface,
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: &View,
        backdrop: (u64, Option<&mut Wallpaper>, Option<&str>),
    ) {
        self.draw_rows((surface, None), memory, painting, view, backdrop);
    }

    /// Repaint the given logical rows of an initialized slot, or the full slot.
    pub fn draw_rows(
        &mut self,
        target: (Surface, Option<Range<i32>>),
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: &View,
        backdrop: (u64, Option<&mut Wallpaper>, Option<&str>),
    ) {
        self.account_position = view
            .row
            .as_ref()
            .map(stilra_ui::widgets::sign_in::AccountRow::position);
        let (Surface { size, scale }, rows) = target;
        let physical = Size::new(
            scale.physical(size.width as i32) as u32,
            scale.physical(size.height as i32) as u32,
        );
        let (revision, wallpaper, output) = backdrop;
        let theme = &painting.look.theme;

        let changed = self.key != (physical, revision);

        if changed {
            self.key = (physical, revision);
            let mut base = theme.greeter_background;
            base.alpha = 255;
            let size = (physical.width as usize, physical.height as usize);
            let blurred = wallpaper.and_then(|wallpaper| {
                BackdropBlur::default()
                    .background(base.premultiplied_argb())
                    .render(&*wallpaper.backdrop(output, size)?, size)
                    .ok()
            });
            self.gradient = gradient(physical.height as usize, base, theme.text3);
            self.background = Some(match blurred {
                Some(mut pixels) if !pixels.is_empty() => {
                    stilra_ui::wash(&mut pixels, theme.lock_scrim);
                    Background::Wallpaper(pixels)
                }
                _ => Background::Gradient(self.gradient.clone()),
            });
        }

        let Some(background) = &self.background else {
            return;
        };

        let width = physical.width as usize;
        let height = size.height as i32;

        if width == 0 {
            return;
        }

        let mut rows = rows.unwrap_or(0..height);

        let (gradient_share, mix_changed) = self.fade;
        let mix = 1.0 - gradient_share;
        self.fade.1 = false;

        if changed || mix_changed || mix < 1.0 || !self.levels.settled() {
            rows = 0..height;
        }

        let bottom = rows.end.min(height);

        for top in (rows.start.max(0)..bottom).step_by(BAND_ROWS as usize) {
            let band = Rect::new(0, top, size.width as i32, BAND_ROWS.min(bottom - top));
            let bounds = band.scaled(scale);
            let first = bounds.y as usize;
            let end = bounds.bottom() as usize;
            let offset = first * width;
            self.pixels.resize((end - first) * width, 0);

            match background {
                Background::Gradient(rows) => {
                    for (pixels, color) in self.pixels.chunks_mut(width).zip(&rows[first..end]) {
                        pixels.fill(*color);
                    }
                }
                Background::Wallpaper(pixels) => {
                    self.pixels.copy_from_slice(&pixels[offset..end * width]);

                    if mix < 1.0 {
                        stage::crossfade(&mut self.pixels, width, &self.gradient[first..end], mix);
                    }
                }
            }

            stage::paint_band(
                &mut self.pixels,
                (band, scale),
                (size, view.sleep),
                self.levels,
                &mut self.scratch,
                |pixels, area, layout| painting.sign_in_region(pixels, area, scale, view, layout),
            );
            memory.copy_pixels(offset, &self.pixels);
        }
    }
}

fn gradient(rows: usize, base: Rgba, tint: Rgba) -> Vec<u32> {
    let height = (rows.max(2) - 1) as f32;

    (0..rows)
        .map(|index| {
            let mut color = base.lerp(tint, 0.13 * (1.0 - index as f32 / height));
            color.alpha = 255;
            color.premultiplied_argb()
        })
        .collect()
}
