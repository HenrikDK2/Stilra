//! Per-output wallpaper and scratch pixels.

mod identity;
mod paint;
pub mod shake;
pub mod sign_in;
pub mod wallpaper;
use crate::{OutputMemory, Size};
pub use identity::Identity;
pub use paint::{Painting, View};

/// Static color or decoded output-sized wallpaper, before the readability scrim.
///
/// ```
/// # use stilra_app::lock_screen::Backdrop;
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
        if size != self.size {
            self.size = size;
            self.background = background(size.width as usize, size.height as usize);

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

            stilra_ui::wash(samples, painting.look.theme.lock_scrim);
        }

        match &self.background {
            Backdrop::Solid(color) => {
                self.pixels.clear();
                self.pixels.resize(size.area(), *color);
            }
            Backdrop::Image(image) => self.pixels.clone_from(image),
        }

        let bounds = (size.width as i32, size.height as i32);
        painting.frame(&mut self.pixels, bounds, view);
        memory.copy_pixels(0, &self.pixels);
    }
}
