//! Per-output greeter buffers and blurred wallpaper.

use super::{Painting, View};
use crate::{OutputMemory, Size, lock_screen::wallpaper::Wallpaper, wl::Scale};
use stilra_image::BackdropBlur;
use stilra_ui::Rgba;

/// Logical dimensions and integer buffer scale of a sign-in surface.
///
/// ```
/// use stilra_app::{Size, wl::Scale, lock_screen::sign_in::Surface};
/// let surface = Surface { size: Size::new(960, 540), scale: Scale::from_integer(2) };
/// ```
pub struct Surface {
    pub size: Size,
    pub scale: Scale,
}

/// Per-output sign-in canvas and wallpaper cache.
///
/// ```ignore
/// screen.draw(surface, memory, &mut painting, &view, (revision, wallpaper));
/// ```
#[derive(Default)]
pub struct Screen {
    key: (Size, u64),
    background: Option<Background>,
    pixels: Vec<u32>,
    account_position: Option<f32>,
}

enum Background {
    Gradient(Vec<u32>),
    Wallpaper(Vec<u32>),
}

impl Screen {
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
        backdrop: (u64, Option<&Wallpaper>),
    ) {
        self.account_position = view.row.as_ref().map(|row| row.position);
        let Surface { size, scale } = surface;
        let physical = Size::new(
            scale.physical(size.width as i32) as u32,
            scale.physical(size.height as i32) as u32,
        );
        let (revision, wallpaper) = backdrop;
        let theme = &painting.look.theme;

        if self.key != (physical, revision) {
            self.key = (physical, revision);
            let mut base = theme.greeter_background;
            base.alpha = 255;
            let blurred = wallpaper.and_then(|image| {
                BackdropBlur::default()
                    .background(base.premultiplied_argb())
                    .render(
                        &image.0,
                        (physical.width as usize, physical.height as usize),
                    )
                    .ok()
            });
            self.background = Some(match blurred {
                Some(mut pixels) if !pixels.is_empty() => {
                    stilra_ui::wash(&mut pixels, theme.lock_scrim);
                    Background::Wallpaper(pixels)
                }
                _ => Background::Gradient(gradient(physical.height as usize, base, theme.text3)),
            });
        }

        match &self.background {
            Some(Background::Gradient(rows)) => {
                self.pixels.resize(physical.area(), 0);

                for (pixels, color) in self
                    .pixels
                    .chunks_mut(physical.width.max(1) as usize)
                    .zip(rows)
                {
                    pixels.fill(*color);
                }
            }
            Some(Background::Wallpaper(pixels)) => self.pixels.clone_from(pixels),
            None => self.pixels.clear(),
        }

        painting.sign_in(&mut self.pixels, size, scale, view);
        memory.copy_pixels(0, &self.pixels);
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
