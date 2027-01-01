//! What the renderer and the compositor state reach the holds through.
use super::{Held, Holds, Miss, TOKEN};
use std::collections::HashSet;
use stilra_sys::event::{Poll, Timer};
use stilra_sys_dmabuf::shm_route::Cause;
use stilra_sys_vulkan_canvas::{Canvas, ShmSource};
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_commit_model::direct::DirectPresent;
use wm_gpu::shm_import::ShmImport;

impl Held {
    /// `attachment`'s pixels at `offset` of `source`.
    #[inline]
    pub fn new(attachment: DirectPresent, (source, offset): (ShmSource, usize)) -> Self {
        let stride = attachment.shm().stride;

        Self {
            attachment,
            source,
            offset,
            stride,
            cpu_only: false,
        }
    }
}

impl Holds {
    /// Why the last hold or expectation of a commit answered no.
    #[inline]
    pub fn miss(&self) -> Option<Miss> {
        self.imports.miss
    }

    /// Records that a commit is not held for a reason its caller found.
    #[inline]
    pub fn refuse(&mut self, miss: Miss) {
        self.imports.miss = Some(miss);
    }

    /// The step and errno behind the last `Miss::Refused` answer.
    #[inline]
    pub fn cause(&self) -> Cause {
        self.imports.cause()
    }

    /// Registers the timer that bounds a hold's wait; false when there is none.
    #[inline]
    pub fn register_timer(&mut self, poll: &Poll) -> bool {
        if self.timer.is_none() {
            self.timer = Timer::registered(poll, TOKEN).ok();
        }

        self.timer.is_some()
    }

    /// The deadline timer fired: it is consumed and no longer armed.
    pub fn timer_fired(&mut self) {
        if let Some(timer) = &mut self.timer {
            drop(timer.consume());
        }

        self.armed = false;
    }

    /// See `Imports::source`.
    #[inline]
    pub fn source(
        &mut self,
        import: &ShmImport,
        canvas: &Canvas,
        resource: &WlBuffer,
        now: u64,
    ) -> Option<(ShmSource, usize)> {
        self.imports.source(import, canvas, resource, now)
    }

    /// Whether a commit of `resource` would be held.
    #[inline]
    pub fn expects(&mut self, resource: &WlBuffer, now: u64) -> bool {
        self.imports.expects(resource, now)
    }

    /// Texture `id` is replaced or gone: its held buffer is released uncopied.
    #[inline]
    pub fn drop_hold(&mut self, id: u32) {
        self.pending.remove(&id);
    }

    /// The buffers the recorded frame copied from, which stay held until it completes.
    #[inline]
    pub fn take_copied(&mut self) -> impl Iterator<Item = DirectPresent> + '_ {
        self.copied.drain(..)
    }

    /// Evicts idle and off-workspace `ShmSource` udmabuf pins and returns the remaining
    /// wait until the next non-pending pin expires, if any. `shown` lists the surfaces on
    /// screen in ascending order; it is only asked for while something is imported.
    pub fn purge_idle(&mut self, now: u64, shown: impl FnOnce() -> Vec<u32>) -> Option<u64> {
        if !self.imports.has_imported() {
            return None;
        }

        let shown = shown();
        let pending = self.pending_buffers();

        self.imports.purge_idle(
            now,
            |id| shown.binary_search(&id).is_ok(),
            |key| pending.contains(key),
        )
    }

    /// Earliest monotonic deadline when a non-pending pinned SHM import can be evicted.
    pub fn next_idle_deadline(&self, shown: impl FnOnce() -> Vec<u32>) -> Option<u64> {
        if !self.imports.has_imported() {
            return None;
        }

        let shown = shown();
        let pending = self.pending_buffers();

        self.imports.next_idle_deadline(
            |id| shown.binary_search(&id).is_ok(),
            |key| pending.contains(key),
        )
    }

    fn pending_buffers(&self) -> HashSet<ObjectId> {
        if self.pending.is_empty() {
            return HashSet::new();
        }

        self.pending
            .values()
            .filter_map(|hold| hold.held().map(|held| held.attachment.buffer().id()))
            .collect()
    }
}
