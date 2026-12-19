//! Per-output wallpaper and scratch pixels.

pub mod feel;
mod identity;
pub mod motion;
mod paint;
pub mod shake;
pub mod sign_in;
pub mod stage;
pub mod wallpaper;
pub use identity::Identity;
pub use paint::{Painting, View};
use std::ops::Range;
use stilra_app::{OutputMemory, Size, wl::Scale};
use stilra_ui::{Rect, wash};

const BAND_ROWS: i32 = 64;

/// Static color or decoded output-sized wallpaper, before the readability scrim.
///
/// ```
/// # use stilra_lock_screen::Backdrop;
/// let background = Backdrop::Solid(0x14161c);
/// ```
pub enum Backdrop {
    Solid(u32),
    Image(Vec<u32>),
}

impl Default for Backdrop {
    fn default() -> Self {
        Self::Solid(0)
    }
}

/// Per-output cache. Reloads and shades the background only when its dimensions change.
///
/// ```ignore
/// screen.draw(size, memory, &mut painting, &view, |_, _| Backdrop::Solid(0x14161c));
/// ```
#[derive(Default)]
pub struct Screen {
    size: Size,
    /// Blurred wallpaper at `size` (physical pixels).
    background: Backdrop,
    pixels: Vec<u32>,
    /// Backdrop rows of a zone while it fades.
    scratch: Vec<u32>,
}

fn repaint_rows(rows: Option<Range<i32>>, height: i32, full: bool) -> Range<i32> {
    let range = if full {
        0..height
    } else {
        rows.unwrap_or(0..height)
    };
    range.start.max(0)..range.end.min(height)
}

impl Screen {
    pub fn draw(
        &mut self,
        size: Size,
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: &View,
        background: impl FnOnce(usize, usize) -> Backdrop,
    ) {
        self.draw_rows(
            (
                sign_in::Surface {
                    size,
                    scale: Scale::from_integer(1),
                },
                None,
            ),
            memory,
            painting,
            view,
            background,
        );
    }

    /// Repaint the given logical rows of an initialized slot, or the full slot.
    pub fn draw_rows(
        &mut self,
        target: (sign_in::Surface, Option<Range<i32>>),
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: &View,
        background: impl FnOnce(usize, usize) -> Backdrop,
    ) {
        let (sign_in::Surface { size, scale }, rows) = target;

        if size.is_empty() {
            return;
        }

        let physical = Size::new(
            scale.physical(size.width as i32) as u32,
            scale.physical(size.height as i32) as u32,
        );
        let width = physical.width as usize;
        let height = size.height as i32;

        if width == 0 {
            return;
        }

        let changed = physical != self.size;

        if changed {
            self.size = physical;
            self.background = background(width, physical.height as usize);

            let samples = match &mut self.background {
                Backdrop::Solid(color) => {
                    *color |= 0xff00_0000;
                    std::slice::from_mut(color)
                }
                Backdrop::Image(pixels) if pixels.len() == physical.area() => pixels.as_mut_slice(),
                Backdrop::Image(_) => {
                    self.background = Backdrop::Solid(0xff00_0000);
                    &mut []
                }
            };

            wash(samples, painting.look.theme.lock_scrim);
        }

        let reading = sign_in::reading(view.time);
        let levels = view.levels;
        let view = view.sign_in(&reading);
        let surface = (size, view.sleep);
        let rows = repaint_rows(rows, height, changed || !levels.settled());

        for top in (rows.start..rows.end).step_by(BAND_ROWS as usize) {
            let band = Rect::new(0, top, size.width as i32, BAND_ROWS.min(rows.end - top));
            let bounds = band.scaled(scale);
            let first = bounds.y as usize;
            let end = bounds.bottom() as usize;
            let offset = first * width;
            self.pixels.resize((end - first) * width, 0);

            match &self.background {
                Backdrop::Solid(color) => self.pixels.fill(*color),
                Backdrop::Image(source) => {
                    self.pixels.copy_from_slice(&source[offset..end * width]);
                }
            }

            stage::paint_band(
                &mut self.pixels,
                (band, scale),
                surface,
                levels,
                &mut self.scratch,
                |pixels, area, layout| painting.sign_in_region(pixels, area, scale, &view, layout),
            );
            memory.copy_pixels(offset, &self.pixels);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::repaint_rows;

    #[test]
    fn repaint_rows_clamps_partial_damage_and_expands_on_full_repaint() {
        assert_eq!(repaint_rows(Some(200..240), 1080, false), 200..240);
        assert_eq!(repaint_rows(Some(-10..2000), 1080, false), 0..1080);
        assert_eq!(repaint_rows(Some(200..240), 1080, true), 0..1080);
        assert_eq!(repaint_rows(None, 1080, false), 0..1080);
    }
}
