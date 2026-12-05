use super::Image;
use crate::{
    effects::Region,
    state::{State, Surface},
};

use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, OwnedFd},
};

use wayland_server::{
    Resource,
    protocol::{wl_buffer::WlBuffer, wl_callback::WlCallback},
};

use stilra_sys::dmabuf::{Access, export_sync_file, sync_file_ready};
use stilra_sys::vk::external::Copy;
pub(crate) const TOKEN: u64 = u64::MAX - 1;

#[derive(Default)]
pub(crate) struct Pending {
    queue: VecDeque<Commit>,
    pub(super) placeholder: bool,
    pub(super) retain_pixels: bool,
    pub(super) active_copy: Option<Copy>,
    spare: Option<stilra_sys::vk::external::HostBuffer>,
    pub current: Option<WlBuffer>,
}

#[derive(Default)]
struct Color {
    description: Option<Option<stilra_color::ColorDescription>>,
    pending: Option<crate::handlers::color_representation::PendingRepresentation>,
    cached: Option<crate::handlers::color_representation::SurfaceRepresentation>,
}

struct Commit {
    // Keep any shm attachment busy while an earlier dma-buf fence is pending.
    shm_lease: Option<crate::render::direct::DirectPresent>,
    presentation:Vec<wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::WpPresentationFeedback>,
    hint: Option<bool>,
    blur: Option<Region>,
    color: Color,
    fence: Option<OwnedFd>,
    needs_copy: bool,
    buffer: Option<Option<WlBuffer>>,
    damage: Vec<wm_core::layout::Rect>,
    callbacks: Vec<WlCallback>,
    opaque: Option<Region>,
    limits: wm_core::floating::Limits,
    layer: crate::state::layers::LayerLayout,
    serial: Option<u64>,
}

impl Commit {
    // Exchange just the state owned by this commit. Requests received while its
    // fence is pending stay on the surface for the next commit.
    fn swap(&mut self, surface: &mut Surface) {
        let feedback = if surface.sub.is_some() {
            &mut surface.presentation.cached
        } else {
            &mut surface.presentation.pending
        };
        std::mem::swap(feedback, &mut self.presentation);
        std::mem::swap(
            surface.tearing.commit_slot(surface.sub.is_some()),
            &mut self.hint,
        );
        std::mem::swap(
            surface.blur.commit_slot(surface.sub.is_some()),
            &mut self.blur,
        );

        if surface.color.is_some() || self.color.description.is_some() {
            let color = surface.color.get_or_insert_with(Default::default);

            let slot = if surface.sub.is_some() {
                &mut color.cached
            } else {
                &mut color.pending
            };
            std::mem::swap(slot, &mut self.color.description);
        }

        if surface.representation.is_some()
            || self.color.pending.is_some()
            || self.color.cached.is_some()
        {
            let repr = surface.representation.get_or_insert_with(Default::default);

            if surface.sub.is_some() {
                std::mem::swap(&mut repr.cached, &mut self.color.cached)
            } else {
                std::mem::swap(&mut repr.pending, &mut self.color.pending)
            }
        }

        std::mem::swap(&mut self.buffer, &mut surface.pending);
        let damage = std::mem::take(&mut self.damage);
        self.damage.extend(surface.damage.iter());
        surface.damage.clear();

        for rect in damage {
            surface.damage.add(rect)
        }

        std::mem::swap(&mut self.opaque, &mut surface.pending_opaque);
        std::mem::swap(&mut self.limits, &mut surface.pending_limits);
        std::mem::swap(&mut self.layer, &mut surface.pending_layer);
        std::mem::swap(&mut self.serial, &mut surface.xpending);
    }
}

impl State {
    pub(crate) fn defer_dma(&mut self, index: usize, callbacks: Option<usize>) -> bool {
        if self.latch_for_scanout(index) {
            return false;
        }

        let surface = &mut self.surfaces[index];
        let image = surface
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|buffer| buffer.data::<Image>());
        let acquire = || -> io::Result<Option<OwnedFd>> {
            let Some(image) = image.filter(|image| image.map.is_some()) else {
                return Ok(None);
            };

            let fd = export_sync_file(image.fd.as_fd(), Access::Read)?;

            if sync_file_ready(fd.as_fd())? {
                return Ok(None);
            }

            self.dma_poll.watch(fd.as_fd(), TOKEN)?;
            Ok(Some(fd))
        };

        let fence = match acquire() {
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

        let gpu_image = image.filter(|image| image.map.is_none());
        let needs_copy = gpu_image.is_some() && !surface.dma.queue.is_empty();

        if surface.dma.queue.is_empty() {
            if let Some(image) = gpu_image {
                surface.dma.retain_pixels = surface.mapped
                    && !surface.dma.placeholder
                    && surface.damage.is_empty()
                    && (surface.image_w, surface.image_h)
                        == (image.width.min(self.w), image.height.min(self.h))
                    && surface.pending.as_ref().and_then(Option::as_ref)
                        == surface.dma.current.as_ref();
                if surface.dma.retain_pixels {
                    return false;
                }

                surface.dma.active_copy =
                    self.copier
                        .start(image, surface.dma.spare.take(), &self.dma_poll);
            }

            if fence.is_none() && surface.dma.active_copy.is_none() {
                return false;
            }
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
            color: Color::default(),
            fence,
            needs_copy,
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

    /// A dma-buf bound for the primary plane latches at once: KMS waits on its acquire
    /// fence (`IN_FENCE_FD`, `Scanout::show`) instead of the compositor. Composed buffers
    /// keep the CPU wait until the renderer can wait on fences. Explicit sync
    /// (`linux-drm-syncobj-v1`) adds its acquire point here.
    ///
    /// Only a mapped surface already on the primary plane qualifies: a buffer that ends
    /// up composed would wait for its fence when its pixels are read.
    fn latch_for_scanout(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let dmabuf = surface
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .is_some_and(|buffer| buffer.data::<Image>().is_some());

        let latch = dmabuf
            && surface.mapped
            && self.scanout.is_some()
            && surface.dma.queue.is_empty()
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

impl Pending {
    pub(crate) fn leave_copy_path(&mut self) {
        self.spare = None;
        self.placeholder = false;
        self.retain_pixels = false;
    }

    pub(super) fn holds(&self, buffer: &WlBuffer) -> bool {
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
        releases.retire(self.current.take());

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
