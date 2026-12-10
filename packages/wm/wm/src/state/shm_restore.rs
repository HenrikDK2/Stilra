//! Pixels of a textured-only surface after its texture is lost with the device.
//!
//! The compositor holds no copy and has released the client's buffer. A client that is
//! not animating usually still has that buffer, unchanged, so the image is read from it
//! again. Nothing is held for this: the surface keeps a weak handle, and a buffer the
//! client destroyed (or resized, or one in another format) leaves the surface to the
//! repaint request (`Surface::request_repaint`). A client drawing its next frame into the
//! buffer shows that frame early, until the commit that was coming anyway.
//!
//! KWin restores from the buffer too, but keeps shm buffers unreleased until replaced
//! (v6.2.0 `src/wayland/surface.cpp` `applyState`, `shmclientbuffer.cpp`), which costs
//! every client a second buffer. wlroots 0.18 releases on upload and stays blank until
//! the next commit (`types/wlr_compositor.c` `surface_commit_state`).

use super::{PixelStorage, Rect, State, Surface};
use crate::handlers::Buffer;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;

impl Surface {
    /// Remembers the shm buffer of the commit being applied, without holding it.
    pub(super) fn note_shm_source(&mut self, buffer: &WlBuffer) {
        self.shm_source = Some(buffer.downgrade());
    }
}

impl State {
    /// Reads the image of surface `index` back from the client's last shm buffer into
    /// freshly allocated pixels. False leaves the surface without an image.
    pub(super) fn reimport_lost_pixels(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let source = surface
            .shm_source
            .as_ref()
            .and_then(|weak| weak.upgrade().ok());

        let Some(resource) = source else {
            return false;
        };

        let Some(buffer) = resource.data::<Buffer>() else {
            return false;
        };

        let limit = self.import_limit(index);
        let surface = &mut self.surfaces[index];

        if buffer.w > limit.0
            || buffer.h > limit.1
            || buffer.alpha != surface.alpha
            || buffer.ten_bit
            || surface.ten_bit
            || surface.hdr.is_some()
            || surface.held.is_some()
        {
            return false;
        }

        // The buffer-size image first, as a commit imports it; then the shown image.
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);
        let scratch = buffer.w as usize * buffer.h.min(16) as usize * 4;

        if buffer.alpha && self.row_scratch.len() < scratch {
            self.row_scratch = PixelStorage::new(scratch);
        }

        surface.scaling.other = None;
        surface.scaling.gpu_pixels = None;
        surface.pixels = PixelStorage::new(buffer.w as usize * buffer.h as usize * 4);
        surface.solid_rows.clear();
        surface.set_shm_image(bounds, buffer);

        let read = buffer.copy_damage(
            bounds,
            buffer.w as usize,
            true,
            &mut surface.pixels,
            &mut surface.solid_rows,
            &mut self.row_scratch,
        );

        if read {
            surface.pixels_lost = false;
            self.show_buffer_image(index);

            if let Some(rect) = self.surfaces[index].rect {
                self.dirty.add(rect);
            }
        }

        read
    }
}
