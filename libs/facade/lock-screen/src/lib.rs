//! Per-output wallpaper and scratch pixels.

pub mod feel;
mod identity;
pub mod motion;
mod paint;
pub mod shake;
mod shared;
pub mod sign_in;
pub mod stage;
pub mod wallpaper;
pub use identity::Identity;
pub use paint::{Painting, View};
use std::{ops::Range, rc::Rc};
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
    /// Blurred and shaded wallpaper at `size` (physical pixels).
    background: Shaded,
    bands: crate::Bands,
    /// Backdrop rows of a zone while it fades.
    scratch: Vec<u32>,
}

/// A [`Backdrop`] after the scrim, shared by the monitors that show the same.
enum Shaded {
    Solid(u32),
    Image(Rc<Vec<u32>>),
}

impl Default for Shaded {
    fn default() -> Self {
        Self::Solid(0)
    }
}

impl Shaded {
    fn new(backdrop: Backdrop, pixels: usize, painting: &mut Painting) -> Self {
        let scrim = painting.look.theme.lock_scrim;

        match backdrop {
            Backdrop::Image(mut image) if image.len() == pixels => {
                wash(&mut image, scrim);
                Self::Image(painting.backdrops.keep(image))
            }
            Backdrop::Image(_) => Self::Solid(0xff00_0000),
            Backdrop::Solid(color) => {
                let mut color = [color | 0xff00_0000];
                wash(&mut color, scrim);
                Self::Solid(color[0])
            }
        }
    }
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
    /// Ask for the backdrop again on the next draw.
    pub fn forget_backdrop(&mut self) {
        self.size = Size::default();
    }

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
            Some(view),
            background,
        );
    }

    /// Repaint the given logical rows of an initialized slot, or the full slot. Without a
    /// `view` the output shows its backdrop only.
    pub fn draw_rows(
        &mut self,
        target: (sign_in::Surface, Option<Range<i32>>),
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: Option<&View>,
        background: impl FnOnce(usize, usize) -> Backdrop,
    ) {
        let sign_in::Surface { size, scale } = target.0;

        if size.is_empty() {
            return;
        }

        let physical = Size::new(
            scale.physical(size.width as i32) as u32,
            scale.physical(size.height as i32) as u32,
        );
        let width = physical.width as usize;

        if width == 0 {
            return;
        }

        let changed = physical != self.size;

        if changed {
            self.size = physical;
            let backdrop = background(width, physical.height as usize);
            self.background = Shaded::new(backdrop, physical.area(), painting);
        }

        let reading = view.map(|view| sign_in::reading(view.time));
        let content = view.zip(reading.as_ref());
        let content = content.map(|(view, reading)| (view.levels, view.sign_in(reading)));
        let moving = content.as_ref().is_some_and(|(at, _)| !at.settled());
        let damage = Damage {
            rows: target.1,
            changed,
            moving,
        };

        self.bands
            .draw(target.0, damage, memory, |pixels, band, first, end| {
                let offset = first * width;
                match &self.background {
                    Shaded::Solid(color) => pixels.fill(*color),
                    Shaded::Image(source) => {
                        pixels.copy_from_slice(&source[offset..end * width]);
                    }
                }

                if let Some((levels, view)) = &content {
                    stage::paint_band(
                        pixels,
                        (band, scale),
                        (size, view.sleep),
                        *levels,
                        &mut self.scratch,
                        |pixels, area, layout| {
                            painting.sign_in_region(pixels, area, scale, view, layout);
                        },
                    );
                }
            });
    }
}

#[derive(Default)]
struct Bands {
    canvas: stilra_app::PixelCanvas,
    moving: bool,
}

struct Damage {
    rows: Option<Range<i32>>,
    changed: bool,
    moving: bool,
}

impl Bands {
    fn draw(
        &mut self,
        sign_in::Surface { size, scale }: sign_in::Surface,
        damage: Damage,
        memory: &mut OutputMemory,
        mut paint: impl FnMut(&mut [u32], Rect, usize, usize),
    ) {
        // The first still frame must also erase the previous moving frame.
        let full = damage.changed || damage.moving || self.moving;
        let rows = repaint_rows(damage.rows, size.height as i32, full);
        self.moving = damage.moving;
        for top in (rows.start..rows.end).step_by(BAND_ROWS as usize) {
            let band = Rect::new(0, top, size.width as i32, BAND_ROWS.min(rows.end - top));
            let bounds = band.scaled(scale);
            let first = bounds.y as usize;
            let end = bounds.bottom() as usize;
            let width = bounds.width as usize;
            self.canvas.paint_band((bounds, width), memory, |pixels| {
                paint(pixels, band, first, end)
            });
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
