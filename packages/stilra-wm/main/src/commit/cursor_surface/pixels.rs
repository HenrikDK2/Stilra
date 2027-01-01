//! Which surfaces are cursor candidates, and the sprite pixels read from their buffers.

use crate::cursor_theme::Image;
use crate::state::Surface;
use crate::window_management::window::WindowSurface as _;
use std::rc::Rc;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::dmabuf;
use wm_buffer::shm::Buffer;
pub(crate) use wm_commit_model::cursor_pixels::CursorPixels;
use wm_commit_model::cursor_pixels::{fits, image_from, read_dmabuf, read_shm};

/// The pixels of `surface`'s newly attached `buffer`, if a cursor can show them.
pub(super) fn read_cursor(surface: &Surface, buffer: &WlBuffer) -> Option<CursorPixels> {
    read(surface, buffer).map(|image| CursorPixels::new(image, surface.scaling.pending))
}

/// Builds the sprite from shm, mapped dma-buf or a completed GPU copy.
fn read(surface: &Surface, buffer: &WlBuffer) -> Option<Rc<Image>> {
    if let Some(shm) = buffer.data::<Buffer>() {
        return read_shm(shm);
    }

    if let Some(pixel) = buffer.data::<wm_buffer::SolidPixel>() {
        return Some(image_from(&pixel.0, 1, 1, true));
    }

    let dma = buffer.data::<dmabuf::Image>()?;

    if dma.map.is_some() {
        return read_dmabuf(dma);
    }

    if !candidate(surface, dma) {
        return None;
    }

    let copy = surface.dma.active_copy.as_ref()?;
    let width = dma.width as usize;
    let height = dma.height as usize;
    let bytes = copy.pixels().ok()??.get(..width * height * 4)?;

    Some(image_from(bytes, width, height, dma.alpha()))
}

pub(crate) fn candidate(surface: &Surface, image: &dmabuf::Image) -> bool {
    !surface.has_role()
        && fits(image.width, image.height)
        && !image.inverted
        && matches!(&image.format, b"AR24" | b"XR24")
}
