//! One output's lock surface: its size, wallpaper copy and buffers.

use crate::{
    app::App,
    background,
    paint::{Painting, View},
};

use stilra_wlclient::{
    Error, LockSurface, Size, SlotRing,
    wayland_client::{
        QueueHandle,
        protocol::{wl_shm::Format, wl_shm::WlShm, wl_surface::WlSurface},
    },
};

pub struct Screen {
    surface: LockSurface,
    size: Size,
    ring: SlotRing,
    /// Blurred wallpaper at `size`.
    background: Vec<u32>,
    pixels: Vec<u32>,
    pub dirty: bool,
    /// A frame was committed at least once.
    pub drawn: bool,
}

impl Screen {
    pub fn new(surface: LockSurface) -> Self {
        Self {
            surface,
            size: Size::default(),
            ring: SlotRing::new(Format::Xrgb8888),
            background: Vec::new(),
            pixels: Vec::new(),
            dirty: false,
            drawn: false,
        }
    }

    pub fn surface(&self) -> &WlSurface {
        self.surface.surface()
    }

    /// The compositor sized the surface: rebuild the wallpaper for it and draw.
    pub fn resize(&mut self, size: Size) {
        if size == self.size || size.is_empty() {
            return;
        }

        self.size = size;
        self.background = background::blurred(size.width as usize, size.height as usize);
        self.dirty = true;
    }

    /// Draws and commits `view` when something changed and a buffer is free.
    pub fn draw(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<App>,
        painting: &mut Painting,
        view: &View,
    ) -> Result<(), Error> {
        if !self.dirty || self.size.is_empty() {
            return Ok(());
        }

        let Some(slot) = self.ring.acquire(shm, queue, self.size)? else {
            return Ok(());
        };

        let size = (self.size.width as i32, self.size.height as i32);

        painting.frame(&self.background, &mut self.pixels, size, view);
        slot.memory().copy_pixels(0, &self.pixels);
        slot.attach(self.surface.surface());
        self.surface.surface().damage(0, 0, size.0, size.1);
        self.surface.surface().commit();
        self.dirty = false;
        self.drawn = true;

        Ok(())
    }
}
