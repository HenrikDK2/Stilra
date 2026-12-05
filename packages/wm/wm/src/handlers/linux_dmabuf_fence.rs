use super::{
    Image,
    commit::{Color, Commit},
};

use crate::handlers::linux_drm_syncobj::Acquire;
use crate::state::State;

use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, OwnedFd},
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

use stilra_sys::dmabuf::{Access, export_sync_file, sync_file_ready};
use stilra_sys::vk::external::Copy;
pub(crate) const TOKEN: u64 = u64::MAX - 1;

#[derive(Default)]
pub(crate) struct Pending {
    queue: VecDeque<Commit>,
    pub(super) placeholder: bool,
    pub(super) retain_pixels: bool,
    pub(super) active_copy: Option<Copy>,
    /// `active_copy` imports the current buffer after it left a plane
    /// (`State::import_lease`); later commits queue behind it.
    pub(super) restoring: bool,
    pub(super) spare: Option<stilra_sys::vk::external::HostBuffer>,
    /// Scratch of the Y'CbCr decode; allocated on the first YCbCr commit.
    pub(super) yuv: Option<super::yuv::Decoding>,
    pub current: Option<WlBuffer>,
}

impl State {
    pub(crate) fn defer_dma(&mut self, index: usize, callbacks: Option<usize>) -> bool {
        let Ok(acquire) = self.take_acquire(index) else {
            return true;
        };

        let Some(acquire) = self.latch_with(index, acquire) else {
            return false;
        };

        let surface = &mut self.surfaces[index];
        let image = surface
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|buffer| buffer.data::<Image>());
        let gpu_image = image.filter(|image| {
            image.map.is_none() && crate::gpu::dmabuf::needs_copy(&mut self.gpu, surface)
        });
        let idle = surface.dma.queue.is_empty() && !surface.dma.restoring;

        // Vulkan samples a GPU buffer in place when the commit applies now: it waits on
        // a pending acquire fence itself.
        let gpu_reader =
            idle && gpu_image.is_none() && image.is_some_and(|image| image.map.is_none());

        let (fence, shown) = match acquire.wait(gpu_reader, &self.dma_poll) {
            Ok(Some(explicit)) => (Ok(explicit.wait), Some(explicit.shown)),
            Ok(None) => (implicit_fence(image, &self.dma_poll), None),
            Err(error) => (Err(error), None),
        };

        let fence = match fence {
            Ok(fence) => fence,
            Err(_) => {
                surface
                    .obj
                    .post_error(0u32, "cannot acquire dma-buf write fence");
                return true;
            }
        };

        if surface.dma.queue.len() >= 64 {
            surface.obj.post_error(0u32, "too many deferred commits");
            return true;
        }

        // The copier waits on implicit fences only: behind a pending acquire point it
        // starts once the point signaled.
        let explicit_wait = shown.is_some() && fence.is_some();
        let needs_copy = gpu_image.is_some() && (!idle || explicit_wait);

        if idle {
            if let Some(image) = gpu_image {
                // Pixels behind a plane lease were never imported.
                surface.dma.retain_pixels = surface.mapped
                    && !surface.dma.placeholder
                    && surface.held.is_none()
                    && surface.damage.is_empty()
                    && (surface.image_w, surface.image_h)
                        == (image.width.min(self.w), image.height.min(self.h))
                    && surface.pending.as_ref().and_then(Option::as_ref)
                        == surface.dma.current.as_ref();
                if surface.dma.retain_pixels {
                    surface.show_acquire(shown);
                    return false;
                }

                if !explicit_wait {
                    surface.dma.active_copy =
                        self.copier
                            .start(image, surface.dma.spare.take(), &self.dma_poll);
                }
            }

            if fence.is_none() && surface.dma.active_copy.is_none() {
                surface.show_acquire(shown);
                return false;
            }
        }

        if explicit_wait {
            let id = surface.id.into();
            self.trace
                .push(crate::trace::Event::Number("syncobj-wait", id));
        }

        let shm_lease = surface
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(crate::render::direct::DirectPresent::from_resource);
        let mut commit = Commit {
            shm_lease,
            presentation: Vec::new(),
            hint: None,
            blur: None,
            alpha: None,
            content: None,
            color: Color::default(),
            fence,
            needs_copy,
            explicit: shown.is_some(),
            buffer: None,
            damage: Vec::new(),
            opaque: None,
            limits: surface.pending_limits,
            layer: surface.pending_layer,
            serial: None,
            callbacks: surface
                .callbacks
                .drain(surface.committed_callbacks..callbacks.unwrap_or(surface.callbacks.len()))
                .collect(),
        };

        commit.swap(surface);
        surface.dma.queue.push_back(commit);

        true
    }

    /// Latches the commit for a KMS plane with its acquire fence (`None`), or hands
    /// `acquire` back. KMS can wait on an acquire point's fence, but not on a point
    /// no fence was submitted for.
    fn latch_with(&mut self, index: usize, acquire: Acquire) -> Option<Acquire> {
        let unsubmitted = matches!(acquire, Acquire::Unsubmitted(_));

        if unsubmitted || !self.latch_for_scanout(index) {
            return Some(acquire);
        }

        let shown = match acquire.wait(true, &self.dma_poll) {
            Ok(explicit) => explicit.map(|explicit| explicit.shown),
            Err(_) => None,
        };

        self.surfaces[index].show_acquire(shown);

        None
    }

    /// A dma-buf bound for a KMS plane (primary or overlay) latches at once: KMS waits on
    /// its acquire fence (`IN_FENCE_FD`, `Scanout::show`) instead of the compositor, and
    /// GPU dma-bufs skip the Vulkan copier while on the plane. Composed buffers keep the
    /// CPU wait until the renderer can wait on fences. With explicit sync
    /// (`linux-drm-syncobj-v1`) KMS waits on the acquire point's fence instead.
    ///
    /// A CPU-readable buffer qualifies only on a mapped surface already on a plane: one
    /// that ends up composed waits for its fence when its pixels are read. A GPU buffer
    /// may also map a surface: if composition needs it, the Vulkan import waits for the
    /// fence on the device (`State::import_lease`).
    fn latch_for_scanout(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let image = surface
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|buffer| buffer.data::<Image>());

        let latch = image.is_some_and(|image| surface.mapped || image.map.is_none())
            && self.scanout.is_some()
            && surface.dma.queue.is_empty()
            && !surface.dma.restoring
            && self.retain_candidate(index);

        if latch {
            let id = surface.id.into();
            self.trace
                .push(crate::trace::Event::Number("dmabuf-scanout-latch", id));
        }

        latch
    }

    pub(crate) fn ready_dma(&mut self) {
        self.dma_release.reap_copies();

        for index in 0..self.surfaces.len() {
            let surface = &mut self.surfaces[index];

            // A later fence may wake epoll before the head of the queue. Drop
            // every signaled fd now, then apply only the ready prefix in order.
            for commit in &mut surface.dma.queue {
                if let Some(fd) = &commit.fence {
                    match sync_file_ready(fd.as_fd()) {
                        Ok(true) => commit.fence = None,
                        Ok(false) => {}
                        Err(_) => {
                            surface.obj.post_error(0u32, "invalid dma-buf fence");
                            return;
                        }
                    }
                }
            }

            if self.finish_lease_import(index) {
                continue;
            }

            loop {
                let surface = &mut self.surfaces[index];
                let Some(head) = surface.dma.queue.front_mut() else {
                    break;
                };

                if head.fence.is_some() {
                    break;
                }

                if std::mem::take(&mut head.needs_copy) {
                    let image = head
                        .buffer
                        .as_ref()
                        .and_then(Option::as_ref)
                        .and_then(|b| b.data::<Image>())
                        .expect("queued GPU image");
                    surface.dma.active_copy =
                        self.copier
                            .start(image, surface.dma.spare.take(), &self.dma_poll);
                }

                if let Some(copy) = &surface.dma.active_copy {
                    match sync_file_ready(copy.completion()) {
                        Ok(false) => break,
                        Ok(true) => {
                            let _ = self.dma_poll.unwatch(copy.completion());
                        }
                        Err(_) => {
                            self.copier.lost();
                            surface.dma.active_copy = None;
                        }
                    }
                }

                let mut commit = surface.dma.queue.pop_front().unwrap();
                commit.swap(surface);
                // Its acquire point signaled before it got here.
                surface.show_acquire(commit.explicit.then_some(None));
                let mut pending_callbacks =
                    surface.callbacks.split_off(surface.committed_callbacks);
                surface.callbacks.append(&mut commit.callbacks);
                self.apply_commit(index);
                let surface = &mut self.surfaces[index];

                if surface.dma.active_copy.is_some() {
                    surface.dma.spare = surface.dma.active_copy.take().and_then(Copy::recycle);
                }

                surface.callbacks.append(&mut pending_callbacks);
                commit.swap(surface);
            }
        }
    }
}

/// The implicit write fence of a CPU-readable dma-buf, watched by `poll`, or `None`
/// once its rendering finished.
fn implicit_fence(
    image: Option<&Image>,
    poll: &stilra_sys::event::Poll,
) -> io::Result<Option<OwnedFd>> {
    let Some(image) = image.filter(|image| image.map.is_some()) else {
        return Ok(None);
    };

    let fd = export_sync_file(image.fd.as_fd(), Access::Read)?;

    if sync_file_ready(fd.as_fd())? {
        return Ok(None);
    }

    poll.watch(fd.as_fd(), TOKEN)?;
    Ok(Some(fd))
}

impl Pending {
    pub(crate) fn leave_copy_path(&mut self) {
        self.spare = None;
        self.placeholder = false;
        self.retain_pixels = false;
    }

    pub(super) fn queue_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub(crate) fn holds(&self, buffer: &WlBuffer) -> bool {
        self.current.as_ref() == Some(buffer)
            || self
                .queue
                .iter()
                .any(|commit| commit.buffer.as_ref().and_then(Option::as_ref) == Some(buffer))
    }

    pub(crate) fn retire(
        &mut self,
        releases: &mut super::Release,
        id: u32,
        trace: &mut crate::trace::Trace,
    ) {
        // A lease import still reads the current buffer: release it once the copy ends.
        let restoring = std::mem::take(&mut self.restoring).then(|| self.active_copy.take());

        match (restoring.flatten(), self.current.take()) {
            (Some(copy), Some(buffer)) => releases.orphans.push((copy, buffer)),
            (_, buffer) => releases.retire(buffer),
        }

        for mut commit in self.queue.drain(..) {
            crate::handlers::presentation::discard(&mut commit.presentation, id, trace);
            let buffer = commit.buffer.take().flatten();

            // Only the queue head can own an in-flight host destination.
            if let (Some(copy), Some(buffer)) = (self.active_copy.take(), buffer.as_ref()) {
                trace.push(crate::trace::Event::Number(
                    "dmabuf-copy-retired",
                    id.into(),
                ));
                releases.orphans.push((copy, buffer.clone()));
            } else if commit.shm_lease.is_none() {
                // A dropped shm lease releases its buffer once no frame holds it.
                releases.retire(buffer);
            }
        }
    }
}
