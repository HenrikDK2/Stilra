//! Shows Y'CbCr buffers under the color representation of their surface.
use super::Image;
use crate::commit::dmabuf::half::DmabufHalfSurfaceOps as _;
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::state::{State, Surface};
use wayland_server::Resource;
use wm_buffer::dmabuf::yuv::conversion::Key;
use wm_core::layout::Rect;

/// `Surface` operations of this module.
pub(crate) trait DmabufYuvSurfaceOps {
    /// The conversion of the Y'CbCr buffer `image` under the representation the last
    /// commit applied; `None` for packed RGB.
    fn current_key(&self, image: &Image) -> Option<Key>;

    /// Like `current_key`, under the representation the next commit applies.
    fn next_key(&self, image: &Image) -> Option<Key>;

    /// Decodes the damaged rows of the Y'CbCr buffer `image` into the surface's pixels
    /// (`w` per row), from its mappings or from `copied`, the copier's host copy. A new
    /// representation damages the whole surface. False when client memory is unreadable.
    fn import_yuv(&mut self, image: &Image, _: (i32, i32), copied: Option<&[u8]>) -> bool;
}

impl DmabufYuvSurfaceOps for Surface {
    #[inline]
    fn current_key(&self, image: &Image) -> Option<Key> {
        let representation = self.hints.representation.as_ref();

        image.key(representation.map(|state| state.current()))
    }

    #[inline]
    fn next_key(&self, image: &Image) -> Option<Key> {
        let representation = self.hints.representation.as_ref();

        image.key(representation.map(|state| state.next()))
    }

    fn import_yuv(&mut self, image: &Image, (w, h): (i32, i32), copied: Option<&[u8]>) -> bool {
        let Some(key) = self.current_key(image) else {
            return false;
        };

        let _conversion =
            stilra_trace::profile::span!("surface-cpu-conversion", [self.id.into(), 0, 0, 0]);
        let decoding = self.dma.yuv.get_or_insert_default();
        let bounds = Rect::new(0, 0, w, h);

        if decoding.prepare(key) {
            self.damage.clear();
            self.damage.add(bounds);
        }

        image.decode_yuv(
            decoding,
            self.damage.rows(bounds),
            copied,
            (&mut self.image.pixels, w as usize),
        )
    }
}

/// `State` operations of this module.
pub(crate) trait DmabufYuvStateOps {
    /// A commit changed the color representation without attaching a buffer:
    /// shows the current Y'CbCr buffer with the new conversion. The renderer
    /// imports it again, mapped buffers decode again, and GPU buffers the
    /// renderer does not sample are copied again (`State::import_lease`).
    fn reconvert_yuv(&mut self, index: usize);
}

impl DmabufYuvStateOps for State {
    fn reconvert_yuv(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];

        // Scanned-out buffers convert on the plane (`render::planes`).
        if surface.held.is_some() {
            return;
        }

        let Some(buffer) = surface.dma.current.clone() else {
            return;
        };

        let Some(image) = buffer.data::<Image>().filter(|image| image.yuv.is_some()) else {
            return;
        };

        if let Some(rect) = surface.rect {
            self.dirty.add(rect);
        }

        if crate::gpu::dmabuf::sampled(&mut self.render.gpu, surface, &buffer) {
            return;
        }

        if image.map.is_some() {
            let (w, h) = (surface.image.w, surface.image.h);
            surface.import(image, w, h, false);
            return;
        }

        self.import_lease(index, &buffer);
    }
}
