//! Which shm commits are left to the frame's GPU copy (`render::gpu::shm_holds`).
use super::{Rect, State};
use crate::lazy::{LazyStateOps as _, LazySurfaceOps as _};
use crate::lazy_leave::LazyLeaveStateOps as _;
use crate::shm::{ShmStateOps as _, ShmSurfaceOps as _};
use stilra_sys_dmabuf::shm_route::Cause;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_commit_shm::holds::GpuShmHoldsRenderer;
use wm_gpu_model::holds::Miss;

use wm_commit_model::direct::DirectPresent;
/// `shm-route` stage of a commit being prepared (arg1).
const PREPARE: u64 = 0;
/// `shm-route` stage of a commit applying (arg1).
const APPLY: u64 = 1;

/// `shm-route`: arg0 surface, arg1 stage (0 prepare, 1 apply), arg2 0 when the GPU
/// copies the commit from the client's pages, else the `Miss` code in the low byte, the
/// failing import step (`shm_route::Step`) in the next and its errno above
/// (`Cause::encode`), arg3 buffer bytes.
fn route(surface: u32, stage: u64, miss: Option<Miss>, cause: Cause, bounds: Rect) {
    stilra_trace::profile::instant!("shm-route", {
        let bytes = bounds.w.max(0) as u64 * bounds.h.max(0) as u64 * 4;

        [
            surface.into(),
            stage,
            miss.map_or(0, |miss| {
                // Only an import refusal has a step; the cause may be left from an earlier one.
                let cause = if miss == Miss::Refused {
                    cause
                } else {
                    Cause::NONE
                };

                cause.encode(miss.code())
            }),
            bytes,
        ]
    });
}

trait ShmGpuStateLocal {
    /// Whether the state lets a frame copy `damage` from a client buffer: a frame will come.
    fn gpu_copy_eligible(&self, has_damage: bool) -> Result<(), Miss>;
}

impl ShmGpuStateLocal for State {
    fn gpu_copy_eligible(&self, has_damage: bool) -> Result<(), Miss> {
        // Whole-image damage is not row-diffed here: the diff copies every row out of
        // the pool and hashes it on the CPU (two passes over the buffer per commit),
        // while the import copies from the client's pages on the GPU for no CPU time.
        // The diff stays the CPU path's way to shrink the upload.
        if !has_damage {
            return Err(Miss::NoDamage);
        }

        // No frame composes while an output is off or a client buffer is scanned out.
        if !self.session.idle.outputs_off.is_empty() || self.direct.presented.is_some() {
            return Err(Miss::NoFrame);
        }

        Ok(())
    }
}

/// `State` operations of this module.
pub trait ShmGpuStateOps {
    /// Whether the pending commit of shm buffer `resource` to surface `index` would
    /// be held for a GPU copy, so that no copy off the loop starts for it.
    fn gpu_copy_expected(&mut self, index: usize, resource: &WlBuffer, bounds: Rect) -> bool;

    /// Holds `attachment` for the next frame's GPU copy instead of copying its damage
    /// now. False when the commit copies on the CPU; a buffer still held for the
    /// surface is copied first then, so staging keeps the commit order.
    fn commit_from_client_pages(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        bounds: Rect,
    ) -> std::io::Result<bool>;

    /// Commit only the imported extent. Source rows still use the client's stride.
    fn import_shm_lazily(&mut self, index: usize, attachment: &DirectPresent, bounds: Rect)
    -> bool;
}

impl ShmGpuStateOps for State {
    fn gpu_copy_expected(&mut self, index: usize, resource: &WlBuffer, bounds: Rect) -> bool {
        // Without imports nothing is asked of the commit: the copy path is as it was.
        if !self.render.gpu.as_ref().is_some_and(|gpu| gpu.copies_shm()) {
            return false;
        }

        let has_damage = self.surfaces[index]
            .damage
            .iter()
            .any(|rect| !rect.clip(bounds).is_empty());
        let answer = self.gpu_copy_eligible(has_damage).and_then(|()| {
            let gpu = self.render.gpu.as_mut().ok_or(Miss::Direct)?;

            if gpu.imports_shm(resource) {
                Ok(())
            } else {
                Err(gpu.shm_miss().unwrap_or(Miss::Refused))
            }
        });

        let cause = self
            .render
            .gpu
            .as_ref()
            .map_or(Cause::NONE, |gpu| gpu.shm_cause());

        route(
            self.surfaces[index].id,
            PREPARE,
            answer.err(),
            cause,
            bounds,
        );

        answer.is_ok()
    }

    fn commit_from_client_pages(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        bounds: Rect,
    ) -> std::io::Result<bool> {
        // Without imports nothing is held, now or before: the copy path is as it was.
        if !self.render.gpu.as_ref().is_some_and(|gpu| gpu.copies_shm()) {
            return Ok(false);
        }

        let surface = &self.surfaces[index];
        let id = surface.id;
        let has_damage = surface
            .damage
            .iter()
            .any(|rect| !rect.clip(bounds).is_empty());
        // A copy made off the loop comes with its commit and is used.
        let eligible = if self
            .shm
            .applying
            .as_ref()
            .is_some_and(|(copy, _)| *copy == id)
        {
            Err(Miss::Prepared)
        } else {
            self.gpu_copy_eligible(has_damage)
        };
        let Some(gpu) = &mut self.render.gpu else {
            return Ok(false);
        };

        // Iterated where used: a held commit allocates no damage list of its own.
        let damage =
            || wm_buffer::shm::copies::clipped_rects(self.surfaces[index].damage.iter(), bounds);
        let held = eligible.and_then(|()| {
            if gpu.hold_shm(id, attachment, damage(), bounds, &self.sync.poll) {
                Ok(())
            } else {
                Err(gpu.shm_miss().unwrap_or(Miss::Refused))
            }
        });

        let cause = gpu.shm_cause();

        route(id, APPLY, held.err(), cause, bounds);

        if held.is_err() {
            gpu.flush_shm_hold(id)?;

            return Ok(false);
        }

        let surface = &mut self.surfaces[index];
        // The rows reach the texture unread.
        for rect in wm_buffer::shm::copies::clipped_rects(surface.damage.iter(), bounds) {
            surface.image.upload.rows.uploaded(&[rect]);
        }

        // Path 3: nothing is copied at commit.
        let mut span = surface.commit_copy_span(bounds, 3);
        super::shm::set_copied(&mut span, 0);

        surface.enter_lazy();

        // As on the copy path, a surface whose diff failed tries it again later.
        surface.image.upload.rows.retry();

        Ok(true)
    }

    fn import_shm_lazily(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        bounds: Rect,
    ) -> bool {
        let buffer = attachment.shm();
        self.surfaces[index].set_shm_image(bounds, buffer);

        // The GPU copies the damage from the client's pages when it can.
        match self.commit_from_client_pages(index, attachment, bounds) {
            Ok(true) => return true,
            Ok(false) if self.commit_lazily(index, buffer, bounds) => return true,
            Ok(false) => {}
            Err(error) => {
                stilra_log::warn!("renderer", "stage held SHM damage before commit: {error}");
                self.drop_lazy(index);
                self.surfaces[index].image.upload.lost = true;
                return self.import_shm_image(index, attachment, false);
            }
        }

        self.surfaces[index]
            .obj
            .post_error(0u32, "unreadable shm buffer");

        false
    }
}
