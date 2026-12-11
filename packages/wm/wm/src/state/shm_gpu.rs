//! Which shm commits are left to the frame's GPU copy (`render::gpu::shm_holds`).
use super::lazy::DIFF_OFF;
use super::{PixelStorage, Rect, State};
use crate::render::direct::DirectPresent;
use crate::render::gpu::shm_holds::Miss;
use wayland_server::protocol::wl_buffer::WlBuffer;

/// `shm-route` stage of a commit being prepared (arg1).
const PREPARE: u64 = 0;
/// `shm-route` stage of a commit applying (arg1).
const APPLY: u64 = 1;

/// `shm-route`: arg0 surface, arg1 stage (0 prepare, 1 apply), arg2 0 when the GPU
/// copies the commit from the client's pages, else the `Miss` code, arg3 buffer bytes.
fn route(surface: u32, stage: u64, miss: Option<Miss>, bounds: Rect) {
    stilra_trace::profile::instant!("shm-route", {
        let bytes = bounds.w.max(0) as u64 * bounds.h.max(0) as u64 * 4;

        [surface.into(), stage, miss.map_or(0, Miss::code), bytes]
    });
}

impl State {
    /// Whether the state lets a frame copy `damage` from a client buffer: a frame will come.
    fn gpu_copy_eligible(&self, damage: &[Rect]) -> Result<(), Miss> {
        // Whole-image damage is not row-diffed here: the diff copies every row out of
        // the pool and hashes it on the CPU (two passes over the buffer per commit),
        // while the import copies from the client's pages on the GPU for no CPU time.
        // The diff stays the CPU path's way to shrink the upload.
        if damage.is_empty() {
            return Err(Miss::NoDamage);
        }

        // No frame composes while an output is off or a client buffer is scanned out.
        if !self.idle.outputs_off.is_empty() || self.presented.is_some() {
            return Err(Miss::NoFrame);
        }

        Ok(())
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
        let answer = self.gpu_copy_eligible(&damage).and_then(|()| {
            let gpu = self.render.gpu.as_mut().ok_or(Miss::Direct)?;

            if gpu.imports_shm(resource) {
                Ok(())
            } else {
                Err(gpu.shm_miss().unwrap_or(Miss::Refused))
            }
        });

        route(self.surfaces[index].id, PREPARE, answer.err(), bounds);

        answer.is_ok()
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
        let eligible = if self
            .applying_copy
            .as_ref()
            .is_some_and(|(copy, _)| *copy == id)
        {
            Err(Miss::Prepared)
        } else {
            self.gpu_copy_eligible(&damage)
        };
        let Some(gpu) = &mut self.render.gpu else {
            return false;
        };

        let held = eligible.and_then(|()| {
            if gpu.hold_shm(id, attachment, damage.clone(), bounds, &self.dma_poll) {
                Ok(())
            } else {
                Err(gpu.shm_miss().unwrap_or(Miss::Refused))
            }
        });

        route(id, APPLY, held.err(), bounds);

        if held.is_err() {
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
