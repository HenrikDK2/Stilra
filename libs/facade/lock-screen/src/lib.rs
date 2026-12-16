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
use stilra_app::{OutputMemory, Size};
use stilra_ui::{Rect, wash};

const BAND_ROWS: i32 = 512;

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
    /// Blurred wallpaper at `size`.
    background: Backdrop,
    pixels: Vec<u32>,
    /// Backdrop rows of a zone while it fades.
    scratch: Vec<u32>,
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
        if size.is_empty() {
            return;
        }

        let width = size.width as usize;
        let height = size.height as i32;

        if size != self.size {
            self.size = size;
            self.background = background(width, height as usize);

            let samples = match &mut self.background {
                Backdrop::Solid(color) => {
                    *color |= 0xff00_0000;
                    std::slice::from_mut(color)
                }
                Backdrop::Image(pixels) if pixels.len() == size.area() => pixels.as_mut_slice(),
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
        self.pixels
            .resize(height.min(BAND_ROWS) as usize * width, 0);

        for top in (0..height).step_by(BAND_ROWS as usize) {
            let rows = BAND_ROWS.min(height - top);
            let first = top as usize * width;
            let band = Rect::new(0, top, size.width as i32, rows);
            let pixels = &mut self.pixels[..rows as usize * width];

            match &self.background {
                Backdrop::Solid(color) => pixels.fill(*color),
                Backdrop::Image(source) => pixels.copy_from_slice(&source[first..][..pixels.len()]),
            }

            stage::paint_band(
                pixels,
                (band, 1.into()),
                surface,
                levels,
                &mut self.scratch,
                |pixels, area, layout| {
                    painting.sign_in_region(pixels, area, 1.into(), &view, layout)
                },
            );
            memory.copy_pixels(first, pixels);
        }
    }
}
