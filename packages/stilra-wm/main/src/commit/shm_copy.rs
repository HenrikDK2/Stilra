//! Which shm commits copy off the event loop (`wm_buffer::shm::copies`).
//!
//! `State::defer_dma` starts the copy of a textured-only commit whose damage is at
//! least `THRESHOLD` bytes and queues the commit like a dma-buf behind an unsignalled
//! fence. The worker's eventfd is watched by the deferred-commit poll
//! (`dmabuf::fence::TOKEN`), so a finished copy wakes `State::ready_dma`, and
//! the commit applies with the copied rows attached to its texture
//! (`State::commit_lazily`).
//!
//! A superseded commit applies just before the newer one, in the same dispatch, so no frame
//! shows it without its pixels. Only commits with no timing constraint and no subsurface tree
//! supersede or are superseded: anything else could hold the newer commit back.

use super::Rect;
use super::State;
use crate::commit::lazy::LazyStateOps as _;
use crate::commit::shm_copy::pixel_copy::ShmCopyPixelCopyStateOps as _;
use crate::commit::shm_gpu::ShmGpuStateOps as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::window::WindowSurface as _;
use crate::trace::Event;
use wayland_server::Resource;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::copies::RowCopy;
use wm_buffer::shm::copies::THRESHOLD;
use wm_buffer::shm::copies::Ticket;
use wm_buffer::shm::copies::Waiting;
use wm_buffer::shm::copies::Wake;
use wm_buffer::shm::copies::Way;
use wm_buffer::shm::copies::clipped;
use wm_buffer::shm::copies::enabled;
use wm_buffer::shm::copies::large_damage;

pub(crate) mod pixel_copy;

/// `State` operations of this module.
pub(crate) trait ShmCopyStateOps {
    /// Starts the off-loop copy of surface `index`'s pending shm commit when it is
    /// large and will apply to the texture; `plain` when the commit has no timing
    /// constraint and no tree. May add a superseded commit's damage to the pending one.
    fn start_shm_copy(&mut self, index: usize, plain: bool) -> Option<Ticket>;

    /// Copies whose commit went with a destroyed surface give their staging back.
    fn sweep_shm_copies(&mut self);

    /// Traces how many copies hold staging whenever that changes; flows check that it
    /// returns to zero.
    fn trace_shm_copies(&mut self);
}

impl ShmCopyStateOps for State {
    fn start_shm_copy(&mut self, index: usize, plain: bool) -> Option<Ticket> {
        if !enabled() {
            return None;
        }

        let surface = &self.surfaces[index];
        // Not a `DirectPresent`: dropping the last one releases the buffer.
        let resource = surface.staged.buffer.as_set()?.clone();
        let buffer = resource.data::<Buffer>()?;
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);

        if !surface.has_role() || self.in_view_of(index, |state| state.retain_candidate(index)) {
            return None;
        }

        let surface = &self.surfaces[index];

        if !self.shm_copy_gate(index, buffer) {
            return self.start_pixel_copy(index, buffer, plain);
        }

        if !large_damage(surface.damage.iter(), bounds) {
            return None;
        }

        // The GPU copies this commit from the client's pages: no CPU copy to move.
        if self.gpu_copy_expected(index, &resource, bounds) {
            return None;
        }

        // Finished copies leave the per-surface bound before it is checked.
        self.shm.copies.collect(self.render.canvas());
        let surface = &mut self.surfaces[index];
        let id = surface.id;
        let mut waiting = Waiting::default();

        match self
            .shm
            .copies
            .make_way(id, plain, surface.dma.tail_copy(), self.render.canvas())
        {
            Way::Free => {}
            Way::Blocked => return None,
            Way::Superseded {
                damage,
                waiting: superseded,
            } => {
                self.trace
                    .push(Event::Number("shm-copy-superseded", id.into()));
                waiting = superseded;

                for rect in damage {
                    surface.damage.add(rect);
                }
            }
        }

        let damage = clipped(surface.damage.iter(), bounds);
        let ticket = self.submit_shm_copy(index, buffer, damage, plain, &mut waiting);

        // Superseded commits whose damage this one now copies inline apply with it.
        waiting.release();

        if ticket.is_some() {
            self.trace.push(Event::Number("shm-copy", id.into()));
        }

        self.trace_shm_copies();

        ticket
    }

    #[inline]
    fn sweep_shm_copies(&mut self) {
        self.shm.copies.sweep(self.render.canvas());
        self.trace_shm_copies();
    }

    #[inline]
    fn trace_shm_copies(&mut self) {
        if let Some(held) = self.shm.copies.held_changed() {
            self.trace.push(Event::Number("shm-copy-held", held as u64));
        }
    }
}

trait ShmCopyStateLocal {
    fn submit_shm_copy(
        &mut self,
        index: usize,
        buffer: &Buffer,
        damage: Vec<Rect>,
        plain: bool,
        waiting: &mut Waiting,
    ) -> Option<Ticket>;
}

impl ShmCopyStateLocal for State {
    fn submit_shm_copy(
        &mut self,
        index: usize,
        buffer: &Buffer,
        damage: Vec<Rect>,
        plain: bool,
        waiting: &mut Waiting,
    ) -> Option<Ticket> {
        let surface = &self.surfaces[index];
        let copy = RowCopy {
            surface: surface.id,
            buffer,
            damage,
            plain,
            rows: &surface.image.upload.rows,
            // Off-thread copies keep only changed rows; a downscale needs their
            // filter margin, so downscaled surfaces only hash rows off-thread
            // and widen/copy changed bands inline when the commit applies.
            hash_only: surface.scaling.downscale.active,
        };
        let wake = Wake {
            poll: &self.sync.poll,
            token: super::dmabuf::fence::TOKEN,
        };

        self.shm
            .copies
            .copy_rows(copy, waiting, self.render.canvas(), &wake)
    }
}

#[cfg(feature = "unit-tests")]
mod burst_tests;
#[cfg(feature = "unit-tests")]
mod downscale_tests;
#[cfg(feature = "unit-tests")]
mod recovery_tests;
