//! Per-output wallpaper and scratch pixels.

use crate::{
    background,
    paint::{Painting, View},
};

use stilra_app::{OutputMemory, Size};

#[derive(Default)]
pub struct Screen {
    size: Size,
    /// Blurred wallpaper at `size`.
    background: Vec<u32>,
    pixels: Vec<u32>,
}

impl Screen {
    pub fn draw(
        &mut self,
        size: Size,
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: &View,
    ) {
        if size != self.size {
            self.size = size;
            self.background = background::blurred(size.width as usize, size.height as usize);
        }

        let bounds = (size.width as i32, size.height as i32);
        painting.frame(&self.background, &mut self.pixels, bounds, view);
        memory.copy_pixels(0, &self.pixels);
    }
}
