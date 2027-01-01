//! GPU dma-bufs leaving a KMS plane: an asynchronous Vulkan import into surface pixels.
//!
//! While a plane shows a GPU dma-buf, wm neither waits for its fence nor copies it.
//! When composition needs the surface again, the copier imports the buffer: the device
//! waits on the client's fence, and its completion fd wakes the event loop
//! (`State::ready_dma`). The main thread never blocks on either.
use super::{Image, fence::gate_passed, readback::Readback};
use crate::commit::dmabuf::renderer_damage::GpuDamageRenderer;
use crate::{
    commit::{
        dmabuf::{
            import::DmabufImportSurfaceOps as _, lease::recovery::DmabufLeaseRecoveryStateOps as _,
        },
        scaled::ScaledStateOps as _,
    },
    state::{PixelStorage, State},
    trace::Event,
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

pub(crate) mod recovery;

/// `State` operations of this module.
pub(crate) trait DmabufLeaseStateOps {
    /// Starts importing `buffer`, the GPU dma-buf surface `index` showed on a plane.
    /// Until the copy lands the surface shows its previous pixels, or black.
    fn import_lease(&mut self, index: usize, buffer: &WlBuffer);

    /// A lease import is in flight; frame dumps wait for it to land.
    fn lease_import_pending(&self) -> bool;

    /// Reads a GPU dma-buf for a frame dump with a blocking Vulkan copy; dumps are test
    /// and screenshot paths, never the frame path. Rows are tightly packed.
    fn read_lease(&mut self, buffer: &WlBuffer) -> Option<Vec<u8>>;

    /// Applies surface `index`'s finished lease import. True while it is still running:
    /// later commits of the surface wait behind it.
    /// `captured` takes the damage of a restored surface that a capture shows.
    fn finish_lease_import(
        &mut self,
        index: usize,
        captured: impl FnOnce(&mut Self, usize),
    ) -> bool;

    /// Shows the restored pixels of `buffer`, surface `index`'s current attachment,
    /// written by `import`, through the CPU path; true while a recovery copy runs.
    fn apply_restored(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        read_white: crate::render::hdr_surface::ReadWhite,
        import: impl FnOnce(&Image, &mut crate::state::Surface, i32, i32, bool) -> bool,
        captured: impl FnOnce(&mut Self, usize),
    ) -> bool;
}

impl DmabufLeaseStateOps for State {
    fn import_lease(&mut self, index: usize, buffer: &WlBuffer) {
        let surface = &mut self.surfaces[index];
        let bytes = surface.image.w as usize * 4 * surface.image.h as usize;

        if surface.image.pixels.len() != bytes {
            surface.image.pixels = PixelStorage::new(bytes);
        }

        // The landed copy repaints the whole image.
        surface.dma.replace_placeholder(true);

        // A queued or copying commit brings its own, newer buffer.
        let busy = surface.dma.active_copy.is_some() || !surface.dma.queue_empty();

        if surface.dma.restoring || busy {
            return;
        }

        let Some(image) = buffer.data::<Image>() else {
            return;
        };

        // No host reader: the renderer reads it back as ten-bit PQ codes.
        if image.half_float() {
            crate::commit::dmabuf::sampled::half_float::read_half_float(self, index);
            return;
        }

        let spare = surface.dma.spare.take();
        let wait = !surface.dma.writes_dropped && !gate_passed();
        surface.dma.active_copy = self.render.copier.start(
            image,
            spare,
            &self.sync.poll,
            crate::commit::dmabuf::sampled::device(&self.render.gpu),
            wait,
        );
        surface.dma.restoring = surface.dma.active_copy.is_some();

        let id = surface.id.into();
        self.trace.push(Event::Number("dmabuf-lease-import", id));
    }

    #[inline]
    fn lease_import_pending(&self) -> bool {
        self.surfaces.iter().any(|surface| surface.dma.restoring)
    }

    fn read_lease(&mut self, buffer: &WlBuffer) -> Option<Vec<u8>> {
        let image = buffer.data::<Image>()?;
        let copy = self
            .render
            .copier
            .copy(
                image,
                None,
                crate::commit::dmabuf::sampled::device(&self.render.gpu),
                !gate_passed(),
            )
            .inspect_err(|error| stilra_log::warn!("dmabuf", "start lease dump: {error}"))
            .ok()?;
        let mut pixels = copy
            .wait_pixels()
            .inspect_err(|error| stilra_log::warn!("dmabuf", "read lease dump: {error}"))
            .ok()?
            .to_vec();
        image.normalize_channels(
            &mut pixels,
            copy.stride(),
            image.width as usize * 4,
            image.height as usize,
        );
        Some(pixels)
    }

    fn finish_lease_import(
        &mut self,
        index: usize,
        captured: impl FnOnce(&mut Self, usize),
    ) -> bool {
        let surface = &mut self.surfaces[index];

        if !surface.dma.restoring {
            return false;
        }

        if let Some(copy) = &mut surface.dma.active_copy {
            match copy.ready(&self.sync.poll, &mut self.sync.readback) {
                Ok(false) => return true,
                Ok(true) => {}
                Err(error) => {
                    stilra_log::warn!("dmabuf", "lease readback failed: {error}");
                    if self.render.copier.copy_failed(copy) {
                        surface.dma.request_recovery();
                    }
                    surface.dma.active_copy = None;
                }
            }
        }

        surface.dma.restoring = false;

        let Some(buffer) = surface.dma.current.clone() else {
            surface.dma.active_copy = None;
            surface.dma.cancel_recovery();
            return false;
        };

        // The placeholder flag set at start makes this a full-image copy.
        self.apply_restored(
            index,
            &buffer,
            crate::render::hdr_surface::ReadWhite::Clear,
            |image, surface, width, height, new| {
                let imported = surface.import(image, width, height, new);
                surface.dma.spare = surface.dma.active_copy.take().and_then(Readback::recycle);
                imported
            },
            captured,
        )
    }

    fn apply_restored(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        read_white: crate::render::hdr_surface::ReadWhite,
        import: impl FnOnce(&Image, &mut crate::state::Surface, i32, i32, bool) -> bool,
        captured: impl FnOnce(&mut Self, usize),
    ) -> bool {
        let surface = &mut self.surfaces[index];
        let image = buffer.data::<Image>().expect("leases hold dma-bufs");
        let size = (image.width, image.height);
        let next = surface
            .scaling
            .current
            .place(size, surface.scale)
            .ok()
            .filter(|placement| !placement.is_identity(size));
        if surface.scaling.placement.is_some() || next.is_some() {
            (surface.image.w, surface.image.h) = size;
        }

        surface.scaling.placement = next;
        surface.scaling.resample = surface.scaling.placement.is_some();

        let (width, height) = (surface.image.w, surface.image.h);

        // Restoration reads the current attachment without consuming the next commit's damage.
        let pending_damage = surface.damage.iter().collect::<Vec<_>>();
        surface.damage.clear();

        if import(image, surface, width, height, false) {
            trace_import(&mut self.trace, surface.id);
        }

        crate::commit::dmabuf::sampled::stop_sampling(&mut self.render.gpu, surface.id);
        self.finish_scaled_import(index);
        let surface = &mut self.surfaces[index];
        surface.refresh_geometry();

        if let Some(rect) = surface.rect {
            self.dirty.add(rect);
        }

        if let Some(gpu) = &mut self.render.gpu {
            gpu.damage(&self.surfaces[index]);
        }

        crate::render::hdr_surface::import_with(self, index, read_white);

        if self.surfaces[index].captured {
            captured(self, index);
        }

        let surface = &mut self.surfaces[index];
        surface.damage.clear();
        for rect in pending_damage {
            surface.damage.add(rect);
        }

        self.recover_dma(index)
    }
}

/// Counts copies of client dma-buf pixels into surface pixels; flows assert none while
/// the buffer is scanned out.
pub(crate) fn trace_import(trace: &mut crate::trace::Trace, id: u32) {
    trace.push(Event::Number("dmabuf-import", id.into()));
}
