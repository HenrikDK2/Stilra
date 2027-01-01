//! Copies of a whole image into fresh storage, for large resizes and first commits.

use super::*;

// begin_scaled_import restores the original buffer before import_shm_image
// decides whether to take fresh pixels. Compare against that same geometry,
// even for CPU crops whose displayed image is smaller than the buffer.
pub(super) fn needs_full_copy(
    surface: &crate::state::Surface,
    buffer: &Buffer,
    size: (i32, i32),
) -> bool {
    let current = surface
        .scaling
        .other
        .as_deref()
        .map_or((surface.image.w, surface.image.h), |image| {
            (image.width, image.height)
        });
    !surface.mapped
        || size != current
        || buffer.alpha != surface.image.alpha
        || surface.image.ten_bit
        || surface.image.upload.lost
}

/// `State` operations of this module.
pub(crate) trait ShmCopyPixelCopyStateOps {
    /// Off-loop full-image copy into fresh `PixelStorage` for large resize/initial commits.
    fn start_pixel_copy(&mut self, index: usize, buffer: &Buffer, plain: bool) -> Option<Ticket>;

    fn submit_pixel_copy(
        &mut self,
        id: u32,
        buffer: &Buffer,
        _: (i32, i32),
        plain: bool,
    ) -> Option<Ticket>;
}

impl ShmCopyPixelCopyStateOps for State {
    fn start_pixel_copy(&mut self, index: usize, buffer: &Buffer, plain: bool) -> Option<Ticket> {
        if buffer.ten_bit || self.render.gpu.is_none() {
            return None;
        }

        let surface = &self.surfaces[index];
        let resample = surface
            .scaling
            .pending
            .place((buffer.w, buffer.h), surface.scale)
            .is_ok_and(|placement| !placement.is_identity((buffer.w, buffer.h)));
        let (width, height) =
            crate::commit::scaled::kept_size((buffer.w, buffer.h), (self.w, self.h), resample);

        if width <= 0 || height <= 0 {
            return None;
        }

        let bytes = width as usize * height as usize * 4;

        if bytes < THRESHOLD {
            return None;
        }

        if !needs_full_copy(surface, buffer, (width, height)) {
            return None;
        }

        let id = surface.id;
        self.shm.copies.collect(self.render.canvas());

        if self.shm.copies.in_flight(id) > 0 {
            return None;
        }

        self.submit_pixel_copy(id, buffer, (width, height), plain)
    }

    fn submit_pixel_copy(
        &mut self,
        id: u32,
        buffer: &Buffer,
        (width, height): (i32, i32),
        plain: bool,
    ) -> Option<Ticket> {
        let wake = Wake {
            poll: &self.sync.poll,
            token: crate::commit::dmabuf::fence::TOKEN,
        };
        let ticket = self
            .shm
            .copies
            .copy_image(id, buffer, (width, height), plain, &wake)?;

        self.trace.push(Event::Number("shm-copy", id.into()));
        self.trace_shm_copies();

        Some(ticket)
    }
}
