use super::held;
use crate::state::State;
use wayland_server::{Resource, protocol::wl_buffer};

#[derive(Default)]
pub(crate) struct Release {
    next: Vec<wl_buffer::WlBuffer>,
    submitted: Vec<wl_buffer::WlBuffer>,
    /// Shm buffers a frame copies on the GPU; dropping one releases it.
    next_shm: Vec<crate::render::direct::DirectPresent>,
    submitted_shm: Vec<crate::render::direct::DirectPresent>,
    pub(super) orphans: Vec<(stilra_sys_vulkan::vk::external::Copy, wl_buffer::WlBuffer)>,
    pub(crate) syncobj: crate::commit::syncobj::Releases,
    /// Scratch for `held::Snapshot`; cleared at the start of every release pass.
    holds_scratch: Vec<wayland_server::backend::ObjectId>,
}

impl Release {
    pub(super) fn reap_copies(&mut self) {
        let mut i = 0;

        while i < self.orphans.len() {
            if matches!(
                stilra_sys_dmabuf::dmabuf::sync_file_ready(self.orphans[i].0.completion()),
                Ok(false)
            ) {
                i += 1;
            } else {
                let (_, buffer) = self.orphans.swap_remove(i);
                self.retire(Some(buffer));
            }
        }
    }

    pub(crate) fn pending(&self) -> bool {
        !self.next.is_empty() || !self.next_shm.is_empty()
    }

    /// Keeps a shm buffer held until the frame that copies from its pages completes.
    pub(crate) fn retire_shm(&mut self, buffer: crate::render::direct::DirectPresent) {
        self.next_shm.push(buffer);
    }

    pub(crate) fn retire(&mut self, buffer: Option<wl_buffer::WlBuffer>) {
        if let Some(buffer) = buffer
            && (buffer.is_alive() || self.syncobj.has_buffer(&buffer))
            && !self.next.contains(&buffer)
        {
            self.next.push(buffer)
        }
    }

    /// Whether a frame or a copy may still read `buffer` before it is released.
    pub(crate) fn holds(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.next.contains(buffer)
            || self.submitted.contains(buffer)
            || self.orphans.iter().any(|(_, orphan)| orphan == buffer)
    }

    pub(crate) fn submit(&mut self) {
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

impl State {
    /// Releases what the next frame would, while the display is off or another session has
    /// it: no frame comes, and a program without a free buffer stops until one does.
    pub(crate) fn release_without_frame(&mut self) {
        let drawing = self
            .render
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.core.pending.is_some() || gpu.core.capture.holds_fence());

        if self.sync.release.pending() && !drawing {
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

        for b in self.sync.release.submitted.drain(..) {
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
                && !self.sync.release.next.contains(&b)
            {
                b.release()
            }
        }

        self.sync.release.submitted_shm.clear();
        self.signal_release_points();
    }

    /// `finish_dma_release` with one surface snapshot shared by the buffer and syncobj
    /// passes. Nothing mutates the surfaces or release state between its build and last query.
    pub(super) fn finish_dma_release_once(&mut self) {
        let mut scratch = std::mem::take(&mut self.sync.release.holds_scratch);
        let mut held = held::Snapshot::new(&self.surfaces, &mut scratch);

        for b in self.sync.release.submitted.drain(..) {
            if b.is_alive()
                && !held::Held::holds(&mut held, &b)
                // perf-ok: small bounded `orphans`; linear scan beats building an index
                && !self.sync.release.orphans.iter().any(|(_, buffer)| buffer == &b)
                // perf-ok: small bounded `next`; linear scan beats building an index
                && !self.sync.release.next.contains(&b)
            {
                b.release()
            }
        }

        self.sync.release.submitted_shm.clear();
        self.sync.release.signal_points(&mut held);
        self.sync.release.holds_scratch = scratch;
    }
}
