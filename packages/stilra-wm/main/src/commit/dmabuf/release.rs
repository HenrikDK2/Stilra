use super::{
    held,
    readback::{Readback, Retry},
};
use crate::state::State;
use stilra_sys::event::Poll;
use wayland_server::{Resource, protocol::wl_buffer};

/// Buffers waiting for the frames of one monitor.
#[derive(Default)]
struct Queue {
    next: Vec<wl_buffer::WlBuffer>,
    submitted: Vec<wl_buffer::WlBuffer>,
    /// Shm buffers a frame copies on the GPU; dropping one releases it.
    next_shm: Vec<crate::render::direct::DirectPresent>,
    submitted_shm: Vec<crate::render::direct::DirectPresent>,
}

impl Queue {
    fn holds(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.next.contains(buffer) || self.submitted.contains(buffer)
    }

    fn submit(&mut self) {
        if self.submitted.is_empty() {
            std::mem::swap(&mut self.next, &mut self.submitted);
        } else {
            let mut seen: std::collections::HashSet<_> =
                self.submitted.iter().map(Resource::id).collect();
            for buffer in self.next.drain(..) {
                if seen.insert(buffer.id()) {
                    self.submitted.push(buffer);
                }
            }
        }

        if self.submitted_shm.is_empty() {
            std::mem::swap(&mut self.next_shm, &mut self.submitted_shm);
        } else {
            self.submitted_shm.append(&mut self.next_shm);
        }
    }
}

#[derive(Default)]
pub(crate) struct Release {
    /// The queue of the monitor whose turn it is.
    queue: Queue,
    /// The others, in no order; a slow monitor delays only the buffers it showed.
    others: Vec<(u32, Queue)>,
    pub(super) orphans: Vec<(Readback, wl_buffer::WlBuffer)>,
    pub(crate) syncobj: crate::commit::syncobj::Releases,
    /// Scratch for `held::Snapshot`; cleared at the start of every release pass.
    holds_scratch: Vec<wayland_server::backend::ObjectId>,
}

impl Release {
    pub(super) fn reap_copies(&mut self, poll: &Poll, retry: &mut Retry) {
        let mut i = 0;

        while i < self.orphans.len() {
            let ready = self.orphans[i]
                .0
                .ready(poll, retry)
                .inspect_err(|error| stilra_log::warn!("dmabuf", "retired readback: {error}"));
            if matches!(ready, Ok(false)) {
                i += 1;
            } else {
                let (_, buffer) = self.orphans.swap_remove(i);
                self.retire(Some(buffer));
            }
        }
    }

    pub(crate) fn pending(&self) -> bool {
        !self.queue.next.is_empty() || !self.queue.next_shm.is_empty()
    }

    /// Keeps a shm buffer held until the frame that copies from its pages completes.
    pub(crate) fn retire_shm(&mut self, buffer: crate::render::direct::DirectPresent) {
        self.queue.next_shm.push(buffer);
    }

    pub(crate) fn retire(&mut self, buffer: Option<wl_buffer::WlBuffer>) {
        if let Some(buffer) = buffer
            && (buffer.is_alive() || self.syncobj.has_buffer(&buffer))
            && !self.queue.next.contains(&buffer)
        {
            self.queue.next.push(buffer)
        }
    }

    /// Whether a frame or a copy may still read `buffer` before it is released.
    pub(crate) fn holds(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.queue.holds(buffer)
            || self.waits_elsewhere(buffer)
            || self.orphans.iter().any(|(_, orphan)| orphan == buffer)
    }

    /// Whether another monitor still has to show a frame without `buffer`.
    fn waits_elsewhere(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.others.iter().any(|(_, queue)| queue.holds(buffer))
    }

    pub(crate) fn submit(&mut self) {
        self.queue.submit();
    }

    /// Exchanges the current queue with the one kept for `monitor`, made on first use.
    pub(crate) fn exchange(&mut self, monitor: u32) {
        let index = self
            .others
            .iter()
            .position(|(kept, _)| *kept == monitor)
            .unwrap_or_else(|| {
                self.others.push((monitor, Queue::default()));
                self.others.len() - 1
            });

        std::mem::swap(&mut self.queue, &mut self.others[index].1);
    }

    /// Runs `act` with the queue of `monitor`, or the current one without.
    pub(crate) fn with(&mut self, monitor: Option<u32>, act: impl FnOnce(&mut Self)) {
        let Some(monitor) = monitor else {
            return act(self);
        };

        self.exchange(monitor);
        act(self);
        self.exchange(monitor);
    }

    /// `monitor` is gone: its buffers wait for the next frame of the current one.
    pub(crate) fn merge(&mut self, monitor: u32) {
        let Some(index) = self.others.iter().position(|(kept, _)| *kept == monitor) else {
            return;
        };

        let (_, gone) = self.others.swap_remove(index);

        for buffer in gone.submitted.into_iter().chain(gone.next) {
            self.retire(Some(buffer));
        }

        self.queue.next_shm.extend(gone.submitted_shm);
        self.queue.next_shm.extend(gone.next_shm);
    }
}

impl State {
    /// Releases what the next frame would, while the display is off or another session has
    /// it: no frame comes, and a program without a free buffer stops until one does.
    pub(crate) fn release_without_frame(&mut self) {
        let drawing = self.render.gpu.as_ref().is_some_and(|gpu| {
            gpu.core.pending.is_some()
                || gpu.core.capture.holds_fence()
                || self.views.several() && !gpu.core.canvas.idle().unwrap_or(true)
        });

        if self.sync.release.pending() && !drawing {
            self.pointer.motion.note_client_event();
            self.sync.release.submit();
            self.finish_dma_release();
        }
    }

    pub(crate) fn finish_dma_release(&mut self) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("dma-release-holds-once") {
            stilra_sys::opt_active!("dma-release-holds-once");
            return self.finish_dma_release_once();
        }

        self.finish_dma_release_old();
    }

    pub(super) fn finish_dma_release_old(&mut self) {
        let mut held = held::SurfaceHolds::new(&self.surfaces);

        let mut submitted = std::mem::take(&mut self.sync.release.queue.submitted);

        for b in submitted.drain(..) {
            if b.is_alive()
                && !held.holds(&b)
                // perf-ok: small bounded `orphans`; linear scan beats building an index
                && !self
                    // perf-ok: small bounded `orphans`; linear scan beats building an index
                    .sync.release
                    // perf-ok: small bounded `orphans`; linear scan beats building an index
                    .orphans
                    .iter()
                    .any(|(_, buffer)| buffer == &b)
                // perf-ok: small bounded `next`; linear scan beats building an index
                && !self.sync.release.queue.next.contains(&b)
                && !self.sync.release.waits_elsewhere(&b)
            {
                b.release()
            }
        }

        self.sync.release.queue.submitted = submitted;
        self.sync.release.queue.submitted_shm.clear();
        self.signal_release_points();
    }

    /// `finish_dma_release` with one surface snapshot shared by the buffer and syncobj
    /// passes. Nothing mutates the surfaces or release state between its build and last query.
    pub(super) fn finish_dma_release_once(&mut self) {
        let mut scratch = std::mem::take(&mut self.sync.release.holds_scratch);
        let mut held = held::Snapshot::new(&self.surfaces, &mut scratch);

        let mut submitted = std::mem::take(&mut self.sync.release.queue.submitted);

        for b in submitted.drain(..) {
            if b.is_alive()
                && !held::Held::holds(&mut held, &b)
                // perf-ok: small bounded `orphans`; linear scan beats building an index
                && !self.sync.release.orphans.iter().any(|(_, buffer)| buffer == &b)
                // perf-ok: small bounded `next`; linear scan beats building an index
                && !self.sync.release.queue.next.contains(&b)
                && !self.sync.release.waits_elsewhere(&b)
            {
                b.release()
            }
        }

        self.sync.release.queue.submitted = submitted;
        self.sync.release.queue.submitted_shm.clear();
        self.sync.release.signal_points(&mut held);
        self.sync.release.holds_scratch = scratch;
    }
}
