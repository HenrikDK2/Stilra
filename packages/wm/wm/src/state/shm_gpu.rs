//! Which shm commits are left to the frame's GPU copy (`render::gpu::shm_holds`).
use super::lazy::DIFF_OFF;
use super::{PixelStorage, Rect, State};
use crate::render::direct::DirectPresent;
use wayland_server::protocol::wl_buffer::WlBuffer;

impl State {
    /// Whether the state lets a frame copy `damage` of surface `index` from a client
    /// buffer: a frame will come, and no CPU pass over the rows is wanted.
    fn gpu_copy_eligible(&self, index: usize, damage: &[Rect], bounds: Rect) -> bool {
        let surface = &self.surfaces[index];

        !damage.is_empty()
            // The row diff turns whole-image damage into the rows that changed; it
            // reads every row, so such a commit stays on the CPU while the diff pays.
            && !surface.diffs_rows(damage, bounds)
            // No frame composes while an output is off or a client buffer is scanned out.
            && self.idle.outputs_off.is_empty()
            && self.presented.is_none()
    }

    /// Whether the pending commit of shm buffer `resource` to surface `index` would
    /// be held for a GPU copy, so that no copy off the loop starts for it.
    pub(super) fn gpu_copy_expected(
        &mut self,
        index: usize,
        resource: &WlBuffer,
        bounds: Rect,
    ) -> bool {
        // Without imports nothing is asked of the commit: the copy path is as it was.
        if !self.render.gpu.as_ref().is_some_and(|gpu| gpu.copies_shm()) {
            return false;
        }

        let damage = super::shm_copy::clipped(self.surfaces[index].damage.iter(), bounds);

        self.gpu_copy_eligible(index, &damage, bounds)
            && self
                .render
                .gpu
                .as_mut()
                .is_some_and(|gpu| gpu.imports_shm(resource))
    }

    /// Holds `attachment` for the next frame's GPU copy instead of copying its damage
    /// now. False when the commit copies on the CPU; a buffer still held for the
    /// surface is copied first then, so staging keeps the commit order.
    pub(super) fn commit_from_client_pages(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        bounds: Rect,
    ) -> bool {
        // Without imports nothing is held, now or before: the copy path is as it was.
        if !self.render.gpu.as_ref().is_some_and(|gpu| gpu.copies_shm()) {
            return false;
        }

        let surface = &self.surfaces[index];
        let id = surface.id;
        let damage = super::shm_copy::clipped(surface.damage.iter(), bounds);
        // A copy made off the loop comes with its commit and is used.
        let eligible = self
            .applying_copy
            .as_ref()
            .is_none_or(|(copy, _)| *copy != id)
            && self.gpu_copy_eligible(index, &damage, bounds);
        let Some(gpu) = &mut self.render.gpu else {
            return false;
        };

        if !(eligible && gpu.hold_shm(id, attachment, damage.clone(), bounds, &self.dma_poll)) {
            gpu.flush_shm_hold(id);

            return false;
        }

        let surface = &mut self.surfaces[index];
        // Path 3: nothing is copied at commit.
        let mut span = surface.commit_copy_span(bounds, 3);
        super::shm::set_copied(&mut span, 0);

        if !surface.lazy {
            surface.pixels = PixelStorage::default();
            surface.lazy = true;
            surface.forget_row_hashes();
        }

        // As on the copy path, a surface whose diff failed tries it again later.
        if surface.diff_score <= DIFF_OFF {
            surface.diff_score += 1;
        }

        surface.solid_rows.iter_mut().for_each(|row| *row = None);
        // The rows reach the texture unread.
        surface.forget_rows(&damage);
        surface.row_epoch = surface.row_epoch.wrapping_add(1);

        true
    }
}
