//! Per-output greeter buffers and blurred wallpaper.

use super::{Painting, View};
use crate::wallpaper::Wallpaper;
use crate::{motion::Levels, stage};
use std::{ops::Range, rc::Rc};
use stilra_app::{OutputMemory, Size, wl::Scale};
use stilra_image_api::Mode;
use stilra_image_render::{BackdropBlur, render};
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
/// screen.draw(surface, memory, &mut painting, &view, (revision, wallpaper, &names));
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
    /// How far the blur has cleared: 0 blurred and dimmed, 1 the sharp backdrop.
    unblur: f32,
    leaving_soon: bool,
    /// The sharp backdrop at the buffer's size, only while leaving or about to.
    sharp: Option<Vec<u32>>,
}

enum Background {
    Gradient(Vec<u32>),
    /// Shared by the outputs that show the same.
    Wallpaper(Rc<Vec<u32>>),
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

    /// Clear the blur and dim towards the sharp backdrop: 0 blurred (the default), 1 sharp, so
    /// a final frame shows exactly what the desktop starts on.
    pub fn set_unblur(&mut self, amount: f32) {
        self.unblur = amount.clamp(0.0, 1.0);
    }

    /// The blur may clear soon: have the sharp backdrop ready, which takes longer than a frame,
    /// so the exit does not lose time to it. `false` frees it unless the blur is clearing.
    pub fn expect_unblur(&mut self, expected: bool) {
        self.leaving_soon = expected;
    }

    /// Make the sharp backdrop over a wallpaper once the blur clears or is about to.
    fn make_sharp(&mut self, wallpaper: Option<&mut Wallpaper>, names: &[String], size: Size) {
        if self.unblur == 0.0 && !self.leaving_soon {
            self.sharp = None;
        } else if self.sharp.is_none() && matches!(self.background, Some(Background::Wallpaper(_)))
        {
            let size = (size.width as usize, size.height as usize);
            self.sharp =
                wallpaper.and_then(|wallpaper| sharp(&*wallpaper.backdrop(names, size)?, size));
        }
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
        backdrop: (u64, Option<&mut Wallpaper>, &[String]),
    ) {
        self.draw_rows((surface, None), memory, painting, Some(view), backdrop);
    }

    /// Repaint the given logical rows of an initialized slot, or the full slot. Without a
    /// `view` the output shows its backdrop only.
    pub fn draw_rows(
        &mut self,
        target: (Surface, Option<Range<i32>>),
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: Option<&View>,
        backdrop: (u64, Option<&mut Wallpaper>, &[String]),
    ) {
        self.account_position = view
            .and_then(|view| view.row.as_ref())
            .map(stilra_ui::widgets::sign_in::AccountRow::position);
        let (Surface { size, scale }, rows) = target;
        let physical = Size::new(
            scale.physical(size.width as i32) as u32,
            scale.physical(size.height as i32) as u32,
        );
        let (revision, mut wallpaper, names) = backdrop;
        let theme = &painting.look.theme;

        let changed = self.key != (physical, revision);

        if changed {
            self.key = (physical, revision);
            let mut base = theme.greeter_background;
            base.alpha = 255;
            let size = (physical.width as usize, physical.height as usize);
            self.sharp = None;
            let blurred = wallpaper.as_deref_mut().and_then(|wallpaper| {
                BackdropBlur::default()
                    .background(base.premultiplied_argb())
                    .render(&*wallpaper.backdrop(names, size)?, size)
                    .ok()
            });
            self.gradient = gradient(physical.height as usize, base, theme.text3);
            self.background = Some(match blurred {
                Some(mut pixels) if !pixels.is_empty() => {
                    stilra_ui::wash(&mut pixels, theme.lock_scrim);
                    Background::Wallpaper(painting.backdrops.keep(pixels))
                }
                _ => Background::Gradient(self.gradient.clone()),
            });
        }

        self.make_sharp(wallpaper, names, physical);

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

        let moving = view.is_some() && !self.levels.settled();

        if changed || mix_changed || mix < 1.0 || self.unblur > 0.0 || moving {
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
                Background::Wallpaper(pixels) => match &self.sharp {
                    Some(sharp) if self.unblur >= 1.0 => {
                        self.pixels.copy_from_slice(&sharp[offset..end * width]);
                    }
                    sharp => {
                        let rows = offset..end * width;
                        let gradient = (&self.gradient[first..end], mix);
                        let sharp = sharp.as_ref().filter(|_| self.unblur > 0.0);

                        stage::wallpaper(
                            &mut self.pixels,
                            (&pixels[rows.clone()], width),
                            (mix < 1.0).then_some(gradient),
                            sharp.map(|sharp| (&sharp[rows], self.unblur)),
                            &mut self.scratch,
                        );
                    }
                },
            }

            if let Some(view) = view {
                stage::paint_band(
                    &mut self.pixels,
                    (band, scale),
                    (size, view.sleep),
                    self.levels,
                    &mut self.scratch,
                    |pixels, area, layout| {
                        painting.sign_in_region(pixels, area, scale, view, layout);
                    },
                );
            }

            memory.copy_pixels(offset, &self.pixels);
        }
    }
}

/// `image` as opaque pixels at exactly `size`, as the desktop composes it.
fn sharp(image: &stilra_image_api::Image, (width, height): (usize, usize)) -> Option<Vec<u32>> {
    if (image.width, image.height) == (width, height) {
        return Some(
            image
                .pixels
                .iter()
                .map(|pixel| pixel | 0xff00_0000)
                .collect(),
        );
    }

    render(Some(image), width, height, Mode::Fill, 0).ok()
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

#[cfg(test)]
mod tests;
